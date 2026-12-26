// WebVTT для своего рендера: реплики, курсив/жирный, грубое положение (верх — песни и надписи)
import { clamp } from './format'

export interface Cue { start: number, end: number, html: string, top: boolean, align: 'start' | 'center' | 'end' }

const TIME = /^(?:(\d+):)?(\d{2}):(\d{2})[.,](\d{3})$/
export function vttTime(text: string): number | null {
  const m = TIME.exec(text.trim())
  return m ? (Number(m[1] ?? 0) * 3600 + Number(m[2]) * 60 + Number(m[3])) * 1000 + Number(m[4]) : null
}

const ENT: Record<string, string> = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&nbsp;': '\u00a0', '&lrm;': '', '&rlm;': '' }
const escape = (s: string) => s.replace(/&(?:amp|lt|gt|nbsp|lrm|rlm);/g, e => ENT[e]!).replace(/[&<>]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' })[c]!)

/** Оставляет только i, b, u; остальные теги и теги ASS {\…} убирает. Результат безопасен для v-html */
export function cueHtml(raw: string): string {
  const text = raw.replace(/\{\\[^}]*\}/g, '').replace(/\\N/g, '\n')
  const open: string[] = []
  let out = ''
  let last = 0
  for (const m of text.matchAll(/<(\/?)([a-z]+)?[^>]*>/gi)) {
    out += escape(text.slice(last, m.index))
    last = m.index + m[0].length
    const tag = (m[2] ?? '').toLowerCase()
    if (!['i', 'b', 'u'].includes(tag)) continue
    if (!m[1]) { open.push(tag); out += `<${tag}>` }
    else if (open.at(-1) === tag) { open.pop(); out += `</${tag}>` }
  }
  out += escape(text.slice(last))
  while (open.length) out += `</${open.pop()}>`
  return out.trim().replace(/\n/g, '<br>')
}

export function parseVtt(source: string): Cue[] {
  const cues: Cue[] = []
  for (const block of source.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n').split(/\n{2,}/)) {
    const lines = block.split('\n').filter((l, i) => l || i)
    const at = lines.findIndex(l => l.includes('-->'))
    if (at < 0 || at > 1) continue
    const [from, rest = ''] = lines[at]!.split('-->')
    const [to = '', ...settings] = rest.trim().split(/\s+/)
    const start = vttTime(from!)
    const end = vttTime(to)
    if (start == null || end == null || end <= start) continue
    const body = lines.slice(at + 1).join('\n')
    const html = cueHtml(body)
    if (!html) continue
    const opt = Object.fromEntries(settings.map(s => s.split(':') as [string, string]))
    const line = opt.line?.endsWith('%') ? Number.parseFloat(opt.line) : null
    cues.push({
      start, end, html,
      top: /\{\\an[789]\}/.test(body) || (line != null && line < 45) || opt.line === '0' || opt.line === '1',
      align: opt.align === 'start' || opt.align === 'left' ? 'start' : opt.align === 'end' || opt.align === 'right' ? 'end' : 'center',
    })
  }
  return cues.sort((a, b) => a.start - b.start)
}

/** Реплики в этот момент; одинаковые (караоке по слогам) — один раз */
export function cuesAt(cues: Cue[], ms: number): Cue[] {
  const seen = new Set<string>()
  return cues.filter(c => c.start <= ms && ms < c.end && !seen.has(c.html) && !!seen.add(c.html))
}

// ─── Субтитры кусками: файл ещё качается из раздачи ───

/** Куски захватывают немного прошлого: на стыках одни и те же реплики приходят дважды */
export function mergeCues(have: Cue[], more: Cue[]): Cue[] {
  const key = (c: Cue) => `${c.start} ${c.end} ${c.html}`
  const seen = new Set(have.map(key))
  return [...have, ...more.filter(c => !seen.has(key(c)) && !!seen.add(key(c)))].sort((a, b) => a.start - b.start)
}

/** Склеивает куски ASS в один текст: заголовок и стили первого, реплики без повторов.
 *  Сравниваем строку целиком: одна надпись бывает в двух слоях с одинаковым текстом */
export function assJoiner() {
  let head = ''
  const lines = new Set<string>()
  return (chunk: string): string => {
    const rows = chunk.replace(/^\uFEFF/, '').split(/\r\n?|\n/)
    if (!head) {
      const events = rows.findIndex(r => /^\[events\]/i.test(r))
      const format = rows.findIndex((r, i) => i > events && /^format:/i.test(r))
      if (events >= 0 && format > 0) head = rows.slice(0, format + 1).join('\n')
    }
    for (const r of rows) if (r.startsWith('Dialogue:')) lines.add(r)
    return head && `${head}\n${[...lines].join('\n')}\n`
  }
}

export const partUrl = (url: string, n: number) => `${url}${url.includes('?') ? '&' : '?'}part=${n}`

/** Берёт кусок под текущее место и следующий заранее. Ошибку повторяет молча, брошенное при перемотке — отменяет */
export function partFeed(o: { partMs: number, durationMs: number, load: (n: number, signal: AbortSignal) => Promise<string>, add: (text: string) => void, aheadMs?: number, retryMs?: number }) {
  const { aheadMs = 60_000, retryMs = 3000 } = o
  const done = new Set<number>()
  const busy = new Map<number, AbortController>()
  /** Когда можно повторить неудавшийся кусок */
  const failed = new Map<number, number>()
  let place = 0
  let timer: ReturnType<typeof setTimeout> | undefined
  let stopped = false
  const part = (ms: number) => Math.floor(clamp(ms, 0, Math.max(0, o.durationMs - 1)) / o.partMs)

  async function take(n: number) {
    const ctl = new AbortController()
    busy.set(n, ctl)
    try {
      const text = await o.load(n, ctl.signal)
      if (ctl.signal.aborted) return
      done.add(n)
      o.add(text)
    }
    catch {
      if (ctl.signal.aborted) return
      failed.set(n, Date.now() + retryMs)
      clearTimeout(timer)
      timer = setTimeout(() => { failed.clear(); at(place) }, retryMs)
    }
    finally { if (busy.get(n) === ctl) busy.delete(n) }
  }
  function at(ms: number) {
    if (stopped) return
    place = ms
    const from = part(ms)
    const to = part(ms + aheadMs)
    for (const [n, ctl] of busy) if (n < from || n > to) { ctl.abort(); busy.delete(n) }
    // Пока ждём повтора, частые отметки времени не должны слать запрос за запросом
    for (let n = from; n <= to; n++) if (!done.has(n) && !busy.has(n) && !(failed.get(n)! > Date.now())) take(n)
  }
  return { at, stop() { stopped = true; clearTimeout(timer); for (const c of busy.values()) c.abort() } }
}

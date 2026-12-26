// Cookie из браузера ↔ одна строка для сервера. Расширения выгружают их по-разному и часто сразу со всех сайтов,
// поэтому файл разбирается здесь: на сервер уходит только то, что относится к нужному сайту

export interface Cookie {
  name: string
  value: string
  /** Без точки в начале; null — в тексте сайт не назван */
  domain: string | null
  path: string
  /** Когда кончится, мс; null — вместе с сеансом браузера или неизвестно */
  expires: number | null
}
/** none — cookie здесь нет; alien — есть, но других сайтов; stale — у всех вышел срок */
export type CookieProblem = 'none' | 'alien' | 'stale'
export interface CookieTaken {
  line: string
  names: string[]
  /** Для какого сайта взяли; null — в тексте не сказано */
  host: string | null
  /** Раньше этого вход не кончится сам: самый поздний срок из взятых */
  until: number | null
  expired: number
}

const NAME = /^[^\s;,="()<>@:\\/[\]?{}]+$/
const site = (s: unknown) => String(s ?? '').trim().toLowerCase().replace(/^[a-z]+:\/\//, '').replace(/[/:].*$/, '').replace(/^\.+/, '') || null
function when(v: unknown): number | null {
  if (v == null || v === '') return null
  const n = typeof v === 'number' ? v : /^-?\d+(\.\d+)?$/.test(String(v).trim()) ? Number(v) : null
  if (n != null) return n > 0 ? (n > 1e11 ? n : n * 1000) : null
  const at = Date.parse(String(v))
  return Number.isNaN(at) ? null : at
}
function cookie(name: unknown, value: unknown, domain?: unknown, path?: unknown, expires?: unknown): Cookie | null {
  const n = String(name ?? '').trim()
  const v = String(value ?? '').trim()
  // Перевод строки или «;» внутри значения подделал бы заголовок
  if (!NAME.test(n) || [...v].some(c => c === ';' || c < ' ' || c === '\x7F')) return null
  return { name: n, value: v, domain: site(domain), path: String(path ?? '').trim() || '/', expires: when(expires) }
}
const real = (list: (Cookie | null)[]) => list.filter(c => c !== null)

/** «Host raw», «expirationDate» и «Domain» — у каждого расширения свои названия одного и того же */
const FIELDS: Record<string, 'name' | 'value' | 'domain' | 'path' | 'expires'> = {
  name: 'name', key: 'name', value: 'value', content: 'value', domain: 'domain', host: 'domain', url: 'domain', path: 'path',
  expires: 'expires', expiration: 'expires', expirationdate: 'expires', expiry: 'expires', expiresmaxage: 'expires',
}
const field = (s: string) => FIELDS[s.toLowerCase().replace(/raw$/, '').replace(/[^a-z]/g, '')]
type Cells = Partial<Record<'name' | 'value' | 'domain' | 'path' | 'expires', unknown>>
const made = (c: Cells) => cookie(c.name, c.value, c.domain, c.path, c.expires)

function fromJson(text: string): Cookie[] | null {
  let data: unknown
  try { data = JSON.parse(text) } catch { return null }
  if (!data || typeof data !== 'object') return null
  const inner = (data as { cookies?: unknown }).cookies
  const list = Array.isArray(data) ? data : Array.isArray(inner) ? inner : null
  if (!list) return real(Object.entries(inner && typeof inner === 'object' ? inner : data).map(([k, v]) => (typeof v === 'string' ? cookie(k, v) : null)))
  return real(list.map((o) => {
    if (!o || typeof o !== 'object') return null
    const cells: Cells = {}
    for (const [k, v] of Object.entries(o)) { const f = field(k); if (f) cells[f] ??= v }
    return made(cells)
  }))
}

const flag = (s?: string) => /^(true|false)$/i.test(s ?? '')
/** Строка cookies.txt: сайт, поддомены, путь, https, срок, имя, значение. Вместо табуляции после копирования бывают пробелы */
function netscape(line: string): Cookie | null {
  const row = line.replace(/^#HttpOnly_/i, '')
  const c = row.includes('\t') ? row.split('\t') : row.trim().split(/\s+/)
  return c.length >= 6 && flag(c[1]) && flag(c[3]) && /^-?\d+(\.\d+)?$/.test(c[4]!) ? cookie(c[5], c.slice(6).join(' '), c[0], c[2], c[4]) : null
}
/** Столбцы строки; разделитель внутри кавычек — часть значения */
function cells(line: string, by: string): string[] {
  const out = ['']
  let quoted = false
  for (let i = 0; i < line.length; i++) {
    const c = line[i]!
    if (c === '"' && quoted && line[i + 1] === '"') { out[out.length - 1] += '"'; i++ }
    else if (c === '"' && (quoted || !out.at(-1)!.trim())) quoted = !quoted
    else if (c === by && !quoted) out.push('')
    else out[out.length - 1] += c
  }
  return out.map(x => x.trim())
}
/** Таблица: из инструментов разработчика или CSV. Без шапки порядок столбцов — как в Chrome */
function fromTable(lines: string[]): Cookie[] {
  for (const by of ['\t', ',', ';', '|']) {
    const head = cells(lines[0]!, by).map(field)
    if (head.includes('name') && head.includes('value')) {
      return real(lines.slice(1).map(l => made(Object.fromEntries(cells(l, by).flatMap((v, i) => (head[i] ? [[head[i], v]] : []))))))
    }
  }
  return real(lines.map((l) => {
    const c = cells(l, '\t')
    return c.length >= 3 && /^\.?[\w-]+(\.[\w-]+)*$/.test(c[2]!) ? cookie(c[0], c[1], c[2], c[3], c[4]) : null
  }))
}
function fromSetCookie(line: string): Cookie | null {
  const [pair = '', ...rest] = line.replace(/^set-cookie:/i, '').split(';')
  const at = pair.indexOf('=')
  const own = Object.fromEntries(rest.map((x) => { const i = x.indexOf('='); return [x.slice(0, i < 0 ? undefined : i).trim().toLowerCase(), i < 0 ? '' : x.slice(i + 1).trim()] }))
  return at > 0 ? cookie(pair.slice(0, at), pair.slice(at + 1), own.domain, own.path, own.expires) : null
}
function fromHeader(text: string): Cookie[] {
  return real(text.replace(/^cookie:/i, '').split(/;|\n/).map((x) => { const at = x.indexOf('='); return at > 0 ? cookie(x.slice(0, at), x.slice(at + 1)) : null }))
}

/** Все cookie из текста, в каком бы виде их ни выгрузили */
export function readCookies(text: string): Cookie[] {
  const clean = text.replace(/^\uFEFF/, '').trim()
  if (!clean) return []
  const json = fromJson(clean)
  if (json) return json
  const lines = clean.split(/\r?\n/).filter(l => l.trim())
  const file = real(lines.filter(l => !l.startsWith('#') || /^#HttpOnly_/i.test(l)).map(netscape))
  if (file.length) return file
  if (lines.some(l => /^set-cookie:/i.test(l))) return real(lines.filter(l => /^set-cookie:/i.test(l)).map(fromSetCookie))
  const table = fromTable(lines)
  return table.length ? table : fromHeader(clean)
}

/** Отправил бы браузер cookie этого домена на адрес из правила: `films.example`, `*.films.example`, `films.example:8080` */
function suits(domain: string, rule: string): boolean {
  const wide = rule.startsWith('*.')
  const host = rule.replace(/^\*\./, '').replace(/:\d+$/, '')
  if (domain === host || domain === `www.${host}`) return true
  // Домен из одного слова («com») не может быть общим для сайтов
  return (domain.includes('.') && host.endsWith(`.${domain}`)) || (wide && domain.endsWith(`.${host}`))
}

/** Только нужное этому сайту. `first` — какой из адресов выбран: у зеркал cookie разные, смешивать их нельзя */
export function takeCookies(all: Cookie[], hosts: string[], first: string[] = [], now = Date.now()): CookieTaken | CookieProblem {
  if (!all.length) return 'none'
  const alive = (c: Cookie) => c.expires == null || c.expires > now
  const nameless = all.filter(c => c.domain == null)
  const groups = hosts.map(host => ({ host, list: all.filter(c => c.domain != null && suits(c.domain, host)) })).filter(g => g.list.length)
  const rank = (g: typeof groups[number]) => (first.includes(g.host) ? 1e6 : 0) + g.list.filter(alive).length
  const best = groups.sort((a, b) => rank(b) - rank(a))[0]
  const list = best?.list ?? nameless
  if (!list.length) return 'alien'
  const good = list.filter(alive)
  if (!good.length) return 'stale'
  // Одно имя дважды: ближе к сайту та, у которой точнее домен, потом путь
  const near = (c: Cookie) => (c.domain?.length ?? 0) * 1000 + c.path.length
  const by = new Map<string, Cookie>()
  for (const c of good) { const had = by.get(c.name); if (!had || near(c) >= near(had)) by.set(c.name, c) }
  const taken = [...by.values()]
  const terms = taken.flatMap(c => (c.expires == null ? [] : [c.expires]))
  return { line: taken.map(c => `${c.name}=${c.value}`).join('; '), names: taken.map(c => c.name), host: best ? best.host.replace(/^\*\./, '') : null, until: terms.length ? Math.max(...terms) : null, expired: list.length - good.length }
}

/** Поле с cookie узнаётся по ключу: у прежних плагинов это обычный секрет */
export const isCookieField = (s: { key: string, kind: string }) => s.kind === 'secret' && /(^|_|-)cookies?$/i.test(s.key)

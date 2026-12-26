// Живой поиск без сервера: источники отвечают вразнобой, один медленный, один отказывает
import type { DiscoverItem, Inside, InsideSound, LiveEvent, TitleRelease } from '../types'
import { ApiFailure } from '../client'

/** Простые формы без градиентов: такими сервер отдаёт значки плагинов */
const sign = (color: string, shape: string) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="${color}"/><g fill="none" stroke="#fff" stroke-width="5" stroke-linecap="round" stroke-linejoin="round">${shape}</g></svg>`)}`
export const SIGNS = {
  shelf: sign('#2f6f62', '<path d="M14 46h36M20 46V20M30 46V26M40 46l-4-24"/>'),
  tape: sign('#8a4b3a', '<circle cx="24" cy="32" r="8"/><circle cx="42" cy="32" r="8"/><path d="M24 40h18"/>'),
  subs: sign('#3d5a94', '<path d="M14 18h36v28H14zM22 36h8M36 36h6"/>'),
  weekend: sign('#7a5a1e', '<path d="M16 26h32v22H16zM16 26l28-10"/>'),
}

interface Ctx { old: boolean, mode: string | null, releases: (id: string, q: URLSearchParams) => TitleRelease[], discover: (q: string) => DiscoverItem[] }
const wait = (ms: number, signal: AbortSignal) => new Promise<void>((ok, fail) => {
  const t = setTimeout(ok, ms)
  signal.addEventListener('abort', () => { clearTimeout(t); fail(new DOMException('', 'AbortError')) })
})

const snd = (lang: string, voice: InsideSound['voice'], studio: string | null, more: Partial<InsideSound> = {}): InsideSound => ({ lang, voice, studio, name: null, channels: 6, codec: 'ac3', outer: false, ...more })
/** Осмотр: одна раздача лучше обещанного, у другой нет обещанной озвучки, третья — образ диска, четвёртая молчит */
async function look(list: TitleRelease[], signal: AbortSignal, on: (e: LiveEvent<unknown>) => void) {
  const base: Inside = { state: 'checked', container: 'MKV', width: 1920, height: 1080, codec: 'hevc', hdr: null, bitrate: 5.4e6, audio: [snd('ru', 'dub', 'Северные голоса'), snd('ru', 'multi', 'Jaskier', { channels: 2, codec: 'aac' }), snd('en', 'original', null)], subs: [{ lang: 'ru', forced: true, outer: false }, { lang: 'ru', forced: false, outer: false }, { lang: 'en', forced: false, outer: false }], files: 12, answeredMs: 420, readMs: 1900 }
  const facts: Partial<TitleRelease>[] = [
    { inside: base, voice: 'dub', studios: ['Северные голоса', 'Jaskier'], subs: ['ru', 'en'], original: true },
    { inside: { ...base, width: 1280, height: 720, codec: 'h264', bitrate: 2.1e6, audio: [snd('en', 'original', null)], subs: [] }, height: 720, hdr: null, voice: null, studios: [], langs: ['en'], original: true },
    { inside: { ...base, state: 'disc', audio: [], subs: [] }, rejected: 'внутри образ диска' },
    { inside: { ...base, audio: [snd('ru', 'multi', 'AniLibria'), snd('ja', 'original', null), snd('ru', null, null, { name: 'Двое у окна', outer: true, channels: 2 })] }, voice: 'multi', langs: ['ru', 'ja'] },
    { inside: { ...base, state: 'silent', audio: [], subs: [], files: 12 } },
    {},
  ]
  const total = Math.min(facts.length, list.length)
  if (!total) { on({ event: 'end', data: { total: 0, order: [], best: null } }); return }
  on({ event: 'look', data: { done: 0, total } })
  const now = [...list]
  for (let i = 0; i < total; i++) {
    await wait(1100, signal)
    now[i] = { ...now[i]!, ...facts[i], recommended: false }
    on(structuredClone({ event: 'items', data: { source: 'look', items: [now[i]], tookMs: 1100 * (i + 1) } }))
    on({ event: 'look', data: { done: i + 1, total } })
  }
  const rank = (r: TitleRelease) => (r.inside?.state === 'silent' ? -100 : 0) + (r.inside?.state === 'checked' ? 5 : 0) + (r.score ?? 0)
  const good = now.filter(r => !r.rejected).sort((a, b) => rank(b) - rank(a))
  on({ event: 'end', data: { total: good.length, order: good.map(r => r.id), best: good[0]?.id ?? null } })
}

export const liveStream = (c: Ctx) => async (path: string, q: URLSearchParams, signal: AbortSignal, on: (e: LiveEvent<unknown>) => void) => {
  if (c.old) throw new ApiFailure(404, 'not_found', '')
  const seen = /^\/titles\/([^/]+)\/releases\/look$/.exec(path)
  if (seen) return await look(c.releases(seen[1]!, q), signal, on)
  const one = /^\/titles\/([^/]+)\/releases\/live$/.exec(path)
  const say = <T>(e: LiveEvent<T>) => on(structuredClone(e) as LiveEvent<unknown>)
  await wait(80, signal)
  if (path === '/discover/live') {
    const s = (q.get('q') ?? '').toLowerCase()
    say({ event: 'start', data: { sources: [{ id: 'library', name: 'Медиатека' }, { id: 'tmdb', name: 'TMDB' }, { id: 'anilist', name: 'AniList' }, { id: 'plugin:shelf', name: 'Домашняя полка', icon: SIGNS.shelf }] } })
    const found = c.discover(s)
    say({ event: 'source', data: { id: 'library', state: 'done', count: 0, tookMs: 20 } })
    await wait(350, signal)
    say({ event: 'items', data: { source: 'tmdb', items: found.filter(x => x.provider === 'tmdb'), tookMs: 350 } })
    say({ event: 'source', data: { id: 'tmdb', state: 'done', count: found.filter(x => x.provider === 'tmdb').length, tookMs: 350 } })
    await wait(900, signal)
    say({ event: 'items', data: { source: 'anilist', items: found.filter(x => x.provider === 'anilist'), tookMs: 1250 } })
    say({ event: 'source', data: { id: 'anilist', state: 'done', count: found.filter(x => x.provider === 'anilist').length, tookMs: 1250 } })
    await wait(1500, signal)
    say({ event: 'source', data: { id: 'plugin:shelf', state: 'failed', count: 0, tookMs: 2750, error: 'Не ответила вовремя' } })
    say({ event: 'end', data: { total: found.length } })
    return
  }
  if (c.mode === 'none') { say({ event: 'start', data: { sources: [] } }); say({ event: 'end', data: { total: 0 } }); return }
  const list = one ? c.releases(one[1]!, q) : c.releases('saito', new URLSearchParams('season=2'))
  const names = ['Полка кинолюбов', 'Домашняя лента', 'Internet Archive', 'Старая полка']
  say({ event: 'start', data: { sources: names.map((name, i) => ({ id: `i${i}`, name, icon: [SIGNS.shelf, SIGNS.tape][i] ?? null })) } })
  const slow = c.mode === 'slow' ? 12 : 1
  const [a, b, d, e, ...rest] = list
  await wait(400, signal)
  if (b && d) say({ event: 'items', data: { source: 'i0', items: [...rest.slice(0, 2), b, d], tookMs: 400 } })
  say({ event: 'source', data: { id: 'i0', state: c.mode === 'silent' ? 'failed' : 'done', count: list.length ? 2 : 0, tookMs: 400, error: c.mode === 'silent' ? 'Не отвечает' : null } })
  say({ event: 'source', data: { id: 'i3', state: 'resting', count: 0, tookMs: 0, error: 'Не отвечал подряд' } })
  await wait(1300, signal)
  if (a) say({ event: 'items', data: { source: 'i2', items: [a, ...rest.slice(2)], tookMs: 1700 } })
  say({ event: 'source', data: { id: 'i2', state: c.mode === 'silent' ? 'failed' : 'done', count: list.length ? 1 : 0, tookMs: 1700, error: c.mode === 'silent' ? 'HTTP 503' : null } })
  say({ event: 'source', data: { id: 'i1', state: 'slow', count: 0, tookMs: 1700 } })
  await wait(2500 * slow, signal)
  if (e) say({ event: 'items', data: { source: 'i1', items: [e], tookMs: 4200 } })
  say({ event: 'source', data: { id: 'i1', state: list.length ? 'done' : 'failed', count: e ? 1 : 0, tookMs: 4200, error: list.length ? null : 'Не ответил вовремя' } })
  say({ event: 'end', data: { total: list.length, best: list.find(r => r.recommended)?.id ?? null, order: [...list].sort((x, y) => (y.score ?? 0) - (x.score ?? 0)).map(r => r.id) } })
}

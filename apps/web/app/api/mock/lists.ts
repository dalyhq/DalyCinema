// Моки переноса списков. `?imp=reading|ready|same|running|done|failed` — с чего начинается перенос
import type { ListImport } from '../types'

// eslint-disable-next-line @typescript-eslint/no-explicit-any -- тело запроса в моке любое
type Route = [string, RegExp, (m: string[], q: URLSearchParams, b: any) => unknown]

export function lists(flags: URLSearchParams): Route[] {
  const blank = (source: ListImport['source'], name: string): ListImport => ({ source, name, state: 'reading', done: 0, total: 0, known: 0, missing: [], statuses: {}, result: null, error: null })
  const ready = { state: 'ready', done: 214, total: 214, known: 13, statuses: { watching: 6, planned: 81, completed: 112, paused: 9, dropped: 4, none: 2 }, missing: ['Клип к забытой песне', 'Очень длинное название спецвыпуска, которого нет ни в одной базе, но человек его посмотрел и поставил оценку'] } as const
  let job: ListImport | null = null
  const first = flags.get('imp')
  if (first) job = Object.assign(blank('anilist', 'mira'), first === 'reading' ? { done: 50, total: 214 } : first === 'ready' ? ready : first === 'same' ? { ...ready, known: 214 } : first === 'running' ? { state: 'running', done: 90, total: 214 } : first === 'done' ? { ...ready, state: 'done', result: { moved: 201, kept: 13, added: 160, lost: 4 } } : { state: 'failed', error: 'такого человека на AniList нет, или его список закрыт' }) as ListImport
  /** Ход настоящий: каждый запрос двигает его дальше */
  function step() {
    if (!job || first) return job
    if (job.state === 'reading') { job.total = 214; job.done += 80; if (job.done >= 214) Object.assign(job, structuredClone(ready)) }
    else if (job.state === 'running') { job.done += 80; if (job.done >= 214) Object.assign(job, { state: 'done', done: 214, result: { moved: 201, kept: 13, added: 160, lost: 4 } }) }
    return job
  }

  return [
    ['GET', /^\/lists\/export$/, () => ({ json: 231, mal: 96, letterboxd: 118, imdb: 0 })],
    ['GET', /^\/lists\/import$/, () => step()],
    ['POST', /^\/lists\/import$/, (_, _q, b) => { job = blank('anilist', b.name) }],
    ['POST', /^\/lists\/import\/file$/, (_, q) => { const name = q.get('name') ?? ''; job = blank(name.endsWith('.xml') ? 'mal' : name.endsWith('.json') ? 'dalycinema' : 'letterboxd', name) }],
    ['POST', /^\/lists\/import\/start$/, () => { if (job) Object.assign(job, { state: 'running', done: 0 }) }],
    ['DELETE', /^\/lists\/import$/, () => { job = null }],
  ]
}

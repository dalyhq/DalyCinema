import type { Step } from '~/api/types'

/** Последние шаги для разбора проблемы: виды экранов и ответы сервера с ошибкой. Живут в памяти, уходят только вместе с сообщением */
const KEEP = 30
let steps: { at: number, kind: Step['kind'], what: string }[] = []

/** Вид экрана для сообщения о проблеме: первое слово адреса без номеров и названий */
export const screenOf = (path: string) => {
  const [, first = '', second = ''] = path.split('/')
  if (!first) return 'home'
  if (first === 'watch') return 'player'
  return ((first === 'admin' || first === 'settings') && /^[a-z]+$/.test(second) ? `${first}-${second}` : first).replace(/[^a-z-]/g, '')
}

export function step(kind: Step['kind'], what: string, now = Date.now()) {
  const last = steps.at(-1)
  if (last?.kind === kind && last.what === what) { last.at = now; return }
  steps = [...steps.slice(1 - KEEP), { at: now, kind, what }]
}
/** Адрес без слов из поиска; номера уберёт сервер */
export const stepApi = (method: string, path: string, status: number) => step('api', `${method} /api${path.split('?')[0]} ${status}`)
export const trail = (now = Date.now()): Step[] => steps.map(s => ({ ago: Math.max(0, Math.round((now - s.at) / 1000)), kind: s.kind, what: s.what }))
export const forget = () => { steps = [] }

import type { Marker, MarkerType, Settings, SkipMode } from '~/api/types'

export const AUTO_CONFIDENCE = 0.8

export const markerAt = (markers: Marker[], ms: number) => markers.find(m => ms >= m.startMs && ms < m.endMs)

/** Режим пропуска для отметки: анонс живёт по правилу эндинга */
export function skipMode(type: MarkerType, skip: Settings['skip']): SkipMode {
  return type === 'preview' ? skip.ending : skip[type]
}

/** Можно ли пропустить самим: только уверенные или проверенные отметки */
export const canAutoSkip = (m: Marker, skip: Settings['skip']) =>
  skipMode(m.type, skip) === 'auto' && (m.verified || m.confidence >= AUTO_CONFIDENCE)

const TAIL: MarkerType[] = ['ending', 'credits', 'preview']
/** Сколько после титров может остаться, чтобы это не считалось сценой */
const TAIL_GAP_MS = 15_000

/** До конца остались только титры и анонс — можно звать следующую серию. Сцена после титров — нельзя */
export function isTail(markers: Marker[], ms: number, durationMs: number): boolean {
  const cur = markerAt(markers, ms)
  if (!cur || !TAIL.includes(cur.type)) return false
  let end = cur.endMs
  for (const m of [...markers].sort((a, b) => a.startMs - b.startMs)) {
    if (TAIL.includes(m.type) && m.startMs >= cur.startMs && m.startMs - end <= TAIL_GAP_MS) end = Math.max(end, m.endMs)
  }
  return durationMs - end <= TAIL_GAP_MS
}

/** Показывать ли «Следующая серия»: титры до конца, а без отметок — последние 20 секунд */
export function nextUpDue(markers: Marker[], ms: number, durationMs: number): boolean {
  if (durationMs <= 0) return false
  if (isTail(markers, ms, durationMs)) return true
  return !markers.some(m => TAIL.includes(m.type)) && durationMs - ms <= 20_000
}

/** Какой лист и какой кадр на нём показывают это место фильма. */
export function boardPlace(s: { columns: number, rows: number, intervalMs: number, count: number }, ms: number) {
  const n = Math.max(0, Math.min(s.count - 1, Math.floor(ms / s.intervalMs)))
  const per = s.columns * s.rows
  return { sheet: Math.floor(n / per), i: n % per }
}

// Стрелки пульта и клавиатуры: куда перейти от одного прямоугольника. Чистая логика — проверяется bun test
export type Way = 'up' | 'down' | 'left' | 'right'
export interface Box { left: number, top: number, right: number, bottom: number }
const gap = (a1: number, a2: number, b1: number, b2: number) => Math.max(0, b1 - a2, a1 - b2)

/** Номер ближайшего в нужную сторону; −1 — там ничего нет */
export function nextBox(from: Box, boxes: Box[], way: Way): number {
  const flat = way === 'left' || way === 'right'
  const cx = (from.left + from.right) / 2
  const cy = (from.top + from.bottom) / 2
  let best = -1
  let least = Infinity
  boxes.forEach((b, i) => {
    const x = (b.left + b.right) / 2
    const y = (b.top + b.bottom) / 2
    if (way === 'right' ? x <= cx + 1 : way === 'left' ? x >= cx - 1 : way === 'down' ? y <= cy + 1 : y >= cy - 1) return
    const dx = gap(from.left, from.right, b.left, b.right)
    const dy = gap(from.top, from.bottom, b.top, b.bottom)
    // Вбок — только по своей строке; вверх и вниз — на соседний ряд, а в нём к ближайшему
    if (flat ? dy > 0 : dy === 0 && gap(from.top + 8, from.bottom - 8, b.top, b.bottom) === 0) return
    const score = flat ? dx + Math.abs(y - cy) * 0.1 : dy + dx * 3 + Math.abs(x - cx) * 0.1
    if (score < least) { least = score; best = i }
  })
  return best
}

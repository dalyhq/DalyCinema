// Кусок звука для мема: сколько берём и откуда. Проверяется bun test
export const SOUND_SECS = 6
export const SOUND_BYTES = 20 << 20

/** Столбики громкости, самый громкий — 1 */
export function loudness(data: Float32Array, n: number): number[] {
  const step = data.length / n
  const bars = Array.from({ length: n }, (_, i) => {
    let top = 0
    const to = Math.min(data.length, Math.ceil((i + 1) * step))
    // Каждый отсчёт не нужен: на глаз не отличить, а песня — это миллионы
    for (let k = Math.floor(i * step), by = Math.max(1, Math.floor(step / 400)); k < to; k += by) top = Math.max(top, Math.abs(data[k]!))
    return top
  })
  const most = Math.max(...bars)
  return most > 0 ? bars.map(b => b / most) : bars
}
/** Своё видео: длиннее уже отвлекает от фильма */
export const CLIP_SECS = 10
export const CLIP_BYTES = 50 << 20
/** Начало куска: не раньше нуля и так, чтобы он влез целиком */
export const cutFrom = (at: number, long: number, take = SOUND_SECS) => Math.max(0, Math.min(at, long - take))
/** Тишину в начале пропускаем сами */
export function firstSound(data: Float32Array, rate: number, take = SOUND_SECS): number {
  const i = data.findIndex(x => Math.abs(x) > 0.02)
  return i < 0 ? 0 : cutFrom(Math.max(0, i / rate - 0.05), data.length / rate, take)
}

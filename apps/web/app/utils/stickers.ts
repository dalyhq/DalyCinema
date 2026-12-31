// Стикеры на кадре: место хранится в долях самой картинки, поэтому у всех прилетает в одно лицо. Проверяется bun test
/** Встроенные рисунки: apps/web/public/stickers, список общий с сервером */
export const PROPS = ['glasses', 'moustache', 'nose', 'crown', 'tears', 'lasers', 'wig', 'horns', 'party', 'hearts', 'steam', 'boom'] as const
export const EMOJI = ['💀', '🤡', '🗿', '🍅', '💩', '🍿', '😱', '🤯', '👀', '💅', '🐸', '🥶'] as const
/** Значки звуков: смайлик и цвет под ним. Список общий с сервером и приложениями */
export const SOUND_ICONS = ['🔊', '🎵', '😂', '🤣', '😭', '😱', '💀', '🤡', '🗿', '😡', '🤯', '🥶', '😏', '😎', '🤨', '🤔', '😴', '🤮', '🙈', '👀', '👏', '👍', '👎', '💪', '🙏', '💩', '🔥', '💥', '💣', '🚨', '📢', '🥁', '🎺', '🎸', '🎉', '❤️', '💔', '🐸', '🐱', '🐶'] as const
export const SOUND_COLORS = ['red', 'orange', 'yellow', 'green', 'teal', 'blue', 'purple', 'pink'] as const
/** Клип крупнее: у него своя картинка */
export const CLIP_SIZE = 0.34
/** Дольше клип не держим, даже если он не кончился */
export const CLIP_MS = 10_000
export const STICKER_SIZES = { min: 0.08, max: 0.7, start: 0.24 }

/** Столько стикер держится на кадре */
export const STICK_MS = 5000

export interface Frame { left: number, top: number, width: number, height: number }
/** Где внутри плеера лежит картинка: без чёрных полос, а при обрезке — вместе с тем, что ушло за край */
export function pictureBox(width: number, height: number, aspect: number, fit: string): Frame {
  const a = Number.isFinite(aspect) && aspect > 0 ? aspect : 16 / 9
  let [w, h] = [width, height]
  if (fit !== 'fill') {
    const wide = width / Math.max(height, 1) > a
    w = wide === (fit === 'cover') ? width : height * a
    h = w / a
  }
  return { left: (width - w) / 2, top: (height - h) / 2, width: w, height: h }
}
/** Точка плеера → доли картинки. Мимо картинки — null */
export function onPicture(b: Frame, x: number, y: number): { x: number, y: number } | null {
  const p = { x: (x - b.left) / b.width, y: (y - b.top) / b.height }
  return p.x >= 0 && p.x <= 1 && p.y >= 0 && p.y <= 1 ? p : null
}
/** Поворот в пределах от −180 до 180 */
export const turned = (a: number) => ((a + 180) % 360 + 360) % 360 - 180
/** Как мем лежит на кадре. Сам не повернул — чуть наклоняем, как наклейку: у каждого броска по-своему, но у всех зрителей одинаково.
 *  Примерку не наклоняем: очки должны сидеть ровно, и видео смотрят прямо */
export function tiltOf(s: { id: string, angle?: number | null, sticker: { imageUrl?: string | null, clipUrl?: string | null } }): number {
  if (s.angle != null) return s.angle
  if (s.sticker.clipUrl || s.sticker.imageUrl?.startsWith('/stickers/')) return 0
  return (Number.parseInt(s.id.slice(-2), 16) % 21) - 10 || 0
}

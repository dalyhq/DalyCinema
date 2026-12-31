import { describe, expect, test } from 'bun:test'
import { onPicture, pictureBox, tiltOf, turned } from '../app/utils/stickers'

describe('стикеры на кадре', () => {
  test('широкий фильм: полосы сверху и снизу не считаются картинкой', () => {
    const b = pictureBox(1600, 900, 2, 'contain')
    expect(b).toEqual({ left: 0, top: 50, width: 1600, height: 800 })
    expect(onPicture(b, 800, 450)).toEqual({ x: 0.5, y: 0.5 })
    expect(onPicture(b, 800, 20)).toBeNull()
  })
  test('одно лицо у всех: место не зависит от окна', () => {
    const at = (w: number, h: number) => { const b = pictureBox(w, h, 2.4, 'contain'); return onPicture(b, b.left + b.width * 0.3, b.top + b.height * 0.4)! }
    for (const p of [at(1920, 1080), at(390, 219), at(900, 1200)]) { expect(p.x).toBeCloseTo(0.3); expect(p.y).toBeCloseTo(0.4) }
  })
  test('обрезка и растяжение', () => {
    expect(pictureBox(1600, 900, 2, 'cover')).toEqual({ left: -100, top: 0, width: 1800, height: 900 })
    expect(pictureBox(1600, 900, 2, 'fill')).toEqual({ left: 0, top: 0, width: 1600, height: 900 })
    expect(pictureBox(1600, 900, Number.NaN, 'contain').height).toBe(900)
  })
})
test('поворот: свой важнее наклона, полный круг возвращается', () => {
  expect([turned(0), turned(180), turned(195), turned(-195), turned(720)]).toEqual([0, -180, -165, 165, 0])
  const s = (sticker: { imageUrl: string, clipUrl?: string }, angle?: number) => tiltOf({ id: '0a', angle, sticker })
  expect(s({ imageUrl: '/api/x' })).toBe(0)
  expect(tiltOf({ id: '14', sticker: { imageUrl: '/api/x' } })).toBe(10)
  expect(tiltOf({ id: '14', angle: 0, sticker: { imageUrl: '/api/x' } })).toBe(0)
  expect(tiltOf({ id: '14', sticker: { imageUrl: '/stickers/crown.png' } })).toBe(0)
  expect(s({ imageUrl: '/stickers/crown.png' }, 90)).toBe(90)
})

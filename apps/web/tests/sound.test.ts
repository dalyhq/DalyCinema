import { expect, test } from 'bun:test'
import { cutFrom, firstSound, loudness } from '../app/utils/sound'

test('столбики: самый громкий — единица, тишина остаётся тишиной', () => {
  const d = new Float32Array(1000)
  d.fill(0.25, 500, 750).fill(-0.5, 750)
  expect(loudness(d, 4)).toEqual([0, 0, 0.5, 1])
  expect(loudness(new Float32Array(100), 4)).toEqual([0, 0, 0, 0])
})
test('кусок не выходит за края', () => {
  expect([cutFrom(-3, 20), cutFrom(5, 20), cutFrom(19, 20), cutFrom(2, 4)]).toEqual([0, 5, 14, 0])
  expect(cutFrom(19, 20, 10)).toBe(10)
})
test('тишина в начале пропускается, а кусок всё равно влезает', () => {
  const d = new Float32Array(2000)
  d.fill(0.5, 800)
  expect(firstSound(d, 100)).toBeCloseTo(7.95)
  d.fill(0, 0, 1900)
  expect(firstSound(d, 100)).toBe(14)
  expect(firstSound(new Float32Array(2000), 100)).toBe(0)
})

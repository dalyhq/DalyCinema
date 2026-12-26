import { expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'
import { NETS, canUpscale, canvasSize, fitNet, half, layerWgsl, lighter, matrices, netFile, parseNet, places } from '../app/utils/upscale'

const read = (n: string) => { const b = readFileSync(new URL(`../public/upscale/${n}.nn`, import.meta.url)); return parseNet(b.buffer.slice(b.byteOffset, b.byteOffset + b.length) as ArrayBuffer) }
const files = [...NETS, 'fine-clean', 'max-clean'].map(n => [n, read(n)] as const)

test('весов ровно столько, сколько просит описание', () => {
  for (const [, n] of files) {
    const l = n.layers.at(-1)!
    expect(l.at + matrices(n, l) * 16 + l.out).toBe(n.weights.length)
    expect(l.out).toBe(4)
  }
  expect(() => parseNet(new ArrayBuffer(16))).toThrow()
})
test('float16', () => { expect([0x3C00, 0xC000, 0x3555, 0x0001, 0].map(half)).toEqual([1, -2, 0.333251953125, 2 ** -24, 0]) })
test('в памяти только живые слои, и никто не пишет туда, откуда читает', () => {
  for (const [, n] of files) {
    const at = places(n)
    n.layers.forEach((l, i) => { for (const j of [...l.in, ...(l.add == null ? [] : [l.add])]) if (j >= 0) expect(at[j]).not.toBe(at[i]) })
  }
  expect(new Set(places(files[2]![1]).slice(0, 6)).size).toBe(3)
})
test('в шейдере каждая матрица умножается один раз', () => {
  for (const [, n] of files) n.layers.forEach((l, i) => expect(new Set(layerWgsl(n, i, true).match(/w\[\d+\]/g)).size).toBe(matrices(n, l)))
})
test('холст не больше экрана и не больше чем вдвое', () => {
  expect(canvasSize({ w: 1920, h: 1080 }, { w: 1280, h: 720 }, 2)).toEqual({ scale: 4 / 3, w: 2560, h: 1440 })
  expect(canvasSize({ w: 1280, h: 720 }, { w: 1920, h: 1080 }, 2)).toEqual({ scale: 3, w: 2560, h: 1440 })
})
test('выбор сети', () => {
  expect([fitNet(3, 41, 'max'), fitNet(3, 41, 'fine'), fitNet(12, 41, 'max'), fitNet(40, 41, 'max'), fitNet(3, 41, 'light')]).toEqual(['max', 'fine', 'fine', 'light', 'light'])
  expect([lighter('max'), lighter('fine'), lighter('light')]).toEqual(['fine', 'light', null])
  expect([netFile('light', true), netFile('max', true), netFile('fine', false)]).toEqual(['light', 'max-clean', 'fine'])
})
test('только рисованное', () => {
  expect(canUpscale({ kind: 'movie', anime: false, genres: ['Мультфильм'] })).toBe(true)
  expect(canUpscale({ kind: 'series', anime: true, genres: [] })).toBe(true)
  expect(canUpscale({ kind: 'movie', anime: false, genres: ['Драма'] })).toBe(false)
})

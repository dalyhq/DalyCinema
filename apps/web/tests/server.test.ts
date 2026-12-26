import { describe, expect, test } from 'bun:test'
import { joinFresh } from '../app/utils/feed'
import { libraryPaths, pathClash } from '../app/utils/library'

const id = (x: { n: number }) => String(x.n)
const rows = (...n: number[]) => n.map(x => ({ n: x }))

describe('живая лента журнала', () => {
  test('новые строки сверху, повторы не двоятся', () => {
    expect(joinFresh(rows(5, 4, 3), rows(3, 2, 1), id).map(x => x.n)).toEqual([5, 4, 3, 2, 1])
  })
  test('нового нет — список тот же', () => {
    expect(joinFresh([], rows(2, 1), id)).toEqual(rows(2, 1))
  })
  test('лента не растёт без конца', () => {
    expect(joinFresh(rows(4, 3), rows(2, 1), id, 3).map(x => x.n)).toEqual([4, 3, 2])
  })
})

describe('папки медиатеки', () => {
  test('вложенная папка мешает в обе стороны', () => {
    expect(pathClash('/media/films/old', ['/media/films'])).toBe('/media/films')
    expect(pathClash('/media', ['/data', '/media/films/'])).toBe('/media/films/')
  })
  test('похожее начало имени — ещё не вложенность', () => {
    expect(pathClash('/media/films2', ['/media/films'])).toBeUndefined()
  })
  test('старый сервер отдаёт одну папку', () => {
    expect(libraryPaths({ path: '/media/films' })).toEqual(['/media/films'])
  })
})

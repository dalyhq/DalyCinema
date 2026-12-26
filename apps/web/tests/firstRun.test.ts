import { expect, test } from 'bun:test'
import { guessFolder } from '../app/utils/firstRun'

const dirs = ['/media', '/media/Фильмы', '/media/TV Shows', '/media/animation', '/media/Anime'].map(path => ({ path, name: path.split('/').pop()! }))
test('папку узнаём по названию целиком', () => {
  expect(guessFolder('movies', dirs)).toBe('/media/Фильмы')
  expect(guessFolder('series', dirs)).toBe('/media/TV Shows')
  expect(guessFolder('anime', dirs)).toBe('/media/Anime')
  expect(guessFolder('movies', [{ name: '/media', path: '/media' }])).toBeUndefined()
})

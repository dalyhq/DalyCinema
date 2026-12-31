import { beforeEach, expect, test } from 'bun:test'
import { caught, framesOf } from '../app/utils/failure'
import { forget, screenOf, step, stepApi, trail } from '../app/utils/trail'

const home = 'https://kino.example.org'
beforeEach(forget)

test('вид экрана не выдаёт, что открыто', () => {
  expect(screenOf('/watch/42?room=1')).toBe('player')
  expect(screenOf('/title/Стеклянный парус')).toBe('title')
  expect(screenOf('/settings/me')).toBe('settings-me')
  expect(screenOf('/')).toBe('home')
})

test('шаги: повтор не копится, поиск не попадает, хранится 30', () => {
  step('screen', 'home', 1000)
  step('screen', 'home', 3000)
  stepApi('GET', '/search?q=Парус', 502)
  expect(trail(8000)[0]).toEqual({ ago: 5, kind: 'screen', what: 'home' })
  expect(trail()[1]!.what).toBe('GET /api/search 502')
  for (let i = 0; i < 50; i++) step('screen', `s${i}`)
  expect(trail()).toHaveLength(30)
})

test('стек Chrome и Safari — одинаковые строки, чужие файлы не берём', () => {
  const want = [{ file: '_nuxt/a.js', function: 'play', line: 1, column: 42 }, { file: '_nuxt/b.js', function: undefined, line: 2, column: 7 }]
  expect(framesOf(`TypeError: x\n    at play (${home}/_nuxt/a.js:1:42)\n    at ${home}/_nuxt/b.js:2:7\n    at z (chrome-extension://q/c.js:1:1)`, home)).toEqual(want)
  expect(framesOf(`play@${home}/_nuxt/a.js:1:42\n@${home}/_nuxt/b.js:2:7`, home)).toEqual(want)
})

test('обрыв связи и расширения — не ошибки сайта', () => {
  const own = (e: Error) => { e.stack = `at play (${home}/_nuxt/a.js:1:42)`; return e }
  expect(caught(own(new TypeError('x is null')), home)?.kind).toBe('TypeError')
  expect(caught(own(new TypeError('Failed to fetch dynamically imported module')), home)).toBeNull()
  expect(caught(Object.assign(new Error('x'), { stack: 'at q (chrome-extension://q/c.js:1:1)' }), home)).toBeNull()
  expect(caught('строка', home)).toBeNull()
})

import { describe, expect, test } from 'bun:test'
import { isCookieField, readCookies, takeCookies } from '../app/utils/cookies'

const NOW = Date.parse('2026-12-23T00:00:00Z')
const LATER = Date.parse('2027-06-01T00:00:00Z') / 1000
const take = (text: string, hosts = ['films.example'], first: string[] = []) => takeCookies(readCookies(text), hosts, first, NOW)
const line = (text: string, hosts?: string[], first?: string[]) => { const t = take(text, hosts, first); return typeof t === 'string' ? t : t.line }

describe('выгрузки из браузера', () => {
  const file = [
    '# Netscape HTTP Cookie File', '# http://curl.haxx.se/rfc/cookie_spec.html', '',
    `.films.example\tTRUE\t/\tTRUE\t${LATER}\tsid\tabc=1`,
    `#HttpOnly_.films.example\tTRUE\t/forum/\tTRUE\t${LATER}\tsession\t0-42-x`,
    `.films.example\tTRUE\t/\tFALSE\t0\tlang\tru`,
    `.bank.example\tTRUE\t/\tTRUE\t${LATER}\tmoney\tsecret`,
  ].join('\n')
  test('cookies.txt, и только нужный сайт', () => {
    expect(take(file)).toEqual({ line: 'sid=abc=1; session=0-42-x; lang=ru', names: ['sid', 'session', 'lang'], host: 'films.example', until: LATER * 1000, expired: 0 })
    expect(line(`\uFEFF${file.replaceAll('\n', '\r\n')}`)).toBe('sid=abc=1; session=0-42-x; lang=ru')
  })
  test('после копирования вместо табуляции пробелы', () => expect(line(file.replaceAll('\t', '   '))).toBe('sid=abc=1; session=0-42-x; lang=ru'))
  test('JSON разных расширений', () => {
    expect(line(JSON.stringify([{ domain: '.films.example', name: 'sid', value: 'a', path: '/', expirationDate: LATER + 0.5, httpOnly: true }, { domain: 'bank.example', name: 'x', value: 'y' }]))).toBe('sid=a')
    expect(line(JSON.stringify([{ 'Host raw': 'https://.films.example/', 'Name raw': 'sid', 'Path raw': '/', 'Content raw': 'b', 'Expires raw': String(LATER) }]))).toBe('sid=b')
    expect(line(JSON.stringify({ cookies: [{ name: 'sid', value: 'c', domain: 'www.films.example', path: '/', expires: -1 }], origins: [] }))).toBe('sid=c')
    expect(line('{"sid":"d","lang":"ru"}')).toBe('sid=d; lang=ru')
  })
  test('таблица из инструментов разработчика и CSV', () => {
    expect(line('sid\ta\t.films.example\t/\t2027-06-01T00:00:00.000Z\t4\t✓\nlang\tru\tfilms.example\t/\tSession\t6')).toBe('sid=a; lang=ru')
    expect(line('Domain,Name,Value,Expires\nfilms.example,sid,"a,b",2027-06-01')).toBe('sid=a,b')
    expect(line('name;value;domain\nsid;"a""b";films.example')).toBe('sid=a"b')
    expect(line('Name\tValue\tDomain\nsid\ta\tother.example')).toBe('alien')
  })
  test('строка и Set-Cookie', () => {
    expect(line('Cookie: sid=a; lang=ru')).toBe('sid=a; lang=ru')
    expect(line('sid=a=b;lang=ru;')).toBe('sid=a=b; lang=ru')
    expect(line('Set-Cookie: sid=a; Domain=.films.example; Path=/; HttpOnly\nset-cookie: old=1; Domain=films.example; Expires=Thu, 01 Jan 2026 00:00:00 GMT')).toBe('sid=a')
  })
})

describe('что подходит', () => {
  const at = (domain: string, name = 'sid', value = '1', expires = LATER) => `${domain}\tTRUE\t/\tTRUE\t${expires}\t${name}\t${value}`
  test('похожие имена сайтов — чужие', () => {
    for (const d of ['evilfilms.example', 'films.example.evil.example', 'example', 'a.films.example']) expect(line(at(d))).toBe('alien')
    expect(line(at('.films.example'), ['www.films.example'])).toBe('sid=1')
    expect(line(at('a.films.example'), ['*.films.example'])).toBe('sid=1')
    expect(line(at('localhost'), ['localhost:8080'])).toBe('sid=1')
  })
  test('зеркала не смешиваются', () => {
    const both = [at('films.example', 'sid', 'a'), at('films.example', 'b', '1'), at('mirror.example', 'sid', 'z')].join('\n')
    expect(line(both, ['mirror.example', 'films.example'])).toBe('sid=a; b=1')
    expect(line(both, ['mirror.example', 'films.example'], ['mirror.example'])).toBe('sid=z')
  })
  test('просроченные не берём', () => {
    expect(line(at('films.example', 'sid', '1', 1000))).toBe('stale')
    expect(take([at('films.example', 'old', '1', 1000), at('films.example')].join('\n'))).toMatchObject({ names: ['sid'], expired: 1 })
  })
  test('у одного имени побеждает более точный домен', () => expect(line([at('www.films.example', 'sid', 'near'), at('.films.example', 'sid', 'far')].join('\n'))).toBe('sid=near'))
  test('не cookie', () => {
    for (const x of ['', 'просто текст', '[]', '{"a":1}', '<html></html>']) expect(line(x)).toBe('none')
    expect(line('[{"name":"a\\r\\nX: 1","value":"1"},{"name":"b","value":"1\\r\\nX: 1"}]')).toBe('none')
  })
  test('поле узнаётся по ключу', () => {
    expect(['cookie', 'site_cookies', 'cookies'].every(key => isCookieField({ key, kind: 'secret' }))).toBe(true)
    expect(isCookieField({ key: 'cookie', kind: 'text' }) || isCookieField({ key: 'cookie_note', kind: 'secret' })).toBe(false)
  })
})

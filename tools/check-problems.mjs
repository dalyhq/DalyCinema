// «Сообщить о проблеме»: что видит администратор, что уходит в Sentry и что из текста вырезано.
// Сервер запущен с DALYCINEMA_PROBLEMS_DSN=http://test@127.0.0.1:<порт сервера + 7>/1 — вместо Sentry отвечает сама проверка.
//   node tools/check-problems.mjs http://localhost:8500
import { createServer } from 'node:http'
import { client, env, need, people, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const PIXEL = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='
const undo = []
const got = []
let status = 503
const message = g => g.contexts.feedback.message
const inbox = createServer((q, r) => {
  let body = ''
  q.on('data', d => { body += d })
  q.on('end', () => { got.push({ url: q.url, auth: q.headers['x-sentry-auth'], raw: body, type: JSON.parse(body.split('\n')[1]).type, ...JSON.parse(body.split('\n')[2]) }); r.writeHead(status).end() })
})
await new Promise(r => inbox.listen(Number(new URL(base).port) + 7, '127.0.0.1', r))
try {
  const api = await client(base)
  const person = people(base, undo)
  const [anna, boris] = [person('Аглая Проверкина', 'viewer'), person('Борис', 'viewer')]
  const film = sql(`INSERT INTO titles (kind, title) VALUES ('movie', 'Стеклянный парус проверки') RETURNING id;`)
  undo.push(async () => { sql(`DELETE FROM titles WHERE id = :'id';`, { id: film }) })

  need((await anna('GET', '/api/me')).json.problems === 'developers', 'приложение знает, что текст увидят и разработчики')
  need((await anna('POST', '/api/problems', { text: '  ' })).json.error.field === 'text', 'пустое не принимаем')
  need((await anna('POST', '/api/problems', { text: 'я'.repeat(2001) })).status === 400, 'слишком длинное — тоже')
  const text = 'Стеклянный парус проверки не играет у Аглая Проверкина на https://kino.example.org/watch/1?room=2, почта a@example.com'
  need((await anna('POST', '/api/problems', { text, screen: 'player', app: '9.9.9 (7)', system: 'iOS 27.2', shot: PIXEL, trail: [{ ago: 9, kind: 'screen', what: 'title' }, { ago: 4, kind: 'api', what: 'GET /api/titles/Парус?q=Парус 502' }, { ago: 1, kind: 'screen', what: 'Стеклянный парус' }] })).status === 204, 'сообщение принято')
  await until(() => got.length === 1, 10000, 'отзыв в Sentry')
  const wire = JSON.stringify(got[0])
  need(got[0].url === '/api/1/envelope/' && got[0].auth.includes('sentry_key=test') && got[0].tags.screen === 'player' && got[0].tags['client.version'] === '9.9.9 (7)', 'Sentry получил экран и версию')
  need(message(got[0]) === '[title] не играет у [name] на [address] почта [email]', `в тексте нет личного: ${message(got[0])}`)
  need(!/Аглая|Проверкина|парус|example/i.test(wire) && !wire.includes(anna.id), 'и во всей посылке тоже')
  need(got[0].release === 'dalycinema@9.9.9' && got[0].tags['server.version'], 'релиз — версия приложения, версия сервера — отдельно')
  need(got[0].contexts.steps.before === '-9s title\n-4s GET /api/titles/{id} 502', 'шаги без номеров и названий')
  need(/^[0-9a-f-]{36}$/.test(got[0].tags['server.id']) && !got[0].tags['server.url'], 'номер установки есть, адреса сервера нет')
  need(JSON.stringify(got[0].user) === '{"geo":{}}', 'город по адресу сервера Sentry не допишет')
  need(got[0].raw.includes('"filename":"screenshot.jpg"'), 'снимок приложен')
  const mine = async (all = '') => (await api('GET', `/api/admin/problems${all}`)).json.items.find(p => p.by.id === anna.id)
  need((await mine()).text === text && (await mine()).waiting && !(await mine()).sentAt, 'администратор видит всё, Sentry не ответил — ждём')

  const shot = `/api/admin/problems/${(await mine()).id}/shot`
  need((await mine()).shot && (await person('Админ', 'viewer,admin')('GET', shot)).status === 200 && (await boris('GET', shot)).status === 403, 'снимок открывает только администратор')
  need((await boris('POST', '/api/problems', { text: 'x', shot: 'AAAA' })).json.error.field === 'shot', 'не картинку не принимаем')

  status = 200
  sql(`UPDATE problems SET send_at = now() WHERE user_id = :'id';`, { id: anna.id })
  need((await boris('POST', '/api/problems', { text: 'Не ищется', screen: '/title/Название' })).status === 204, 'второе сообщение принято')
  await until(async () => (await mine()).sentAt, 10000, 'повторная отправка')
  need(got.filter(g => g.event_id === got[0].event_id).length === 2 && !(await mine()).waiting, 'повтор — с тем же номером, и больше не ждёт')
  need(!got.find(g => message(g) === 'Не ищется').tags.screen, 'адрес вместо вида экрана не берём')

  const vera = person('Вера', 'viewer')
  const count = got.length
  const theirs = async who => (await api('GET', '/api/admin/problems')).json.items.find(p => p.by.id === who.id)
  await vera('PATCH', '/api/me/settings', { shareProblems: false })
  await vera('POST', '/api/problems', { text: 'Только администратору' })
  need(!(await theirs(vera)).waiting, 'человек выключил отправку — сообщение видит только администратор')
  await vera('PATCH', '/api/me/settings', { shareProblems: true })
  status = 503
  await vera('POST', '/api/problems', { text: 'Ждёт отправки' })
  await until(() => got.length === count + 1, 10000, 'попытка отправить')
  status = 200
  undo.push(() => api('PATCH', '/api/admin/settings', { problemsToDevelopers: true }))
  await api('PATCH', '/api/admin/settings', { problemsToDevelopers: false })
  need((await vera('GET', '/api/me')).json.problems === 'server', 'администратор выключил отправку — приложения об этом знают')
  sql(`UPDATE problems SET send_at = now() WHERE user_id = :'id' AND send_at IS NOT NULL;`, { id: vera.id })
  await vera('POST', '/api/problems', { text: 'И это тоже' })
  await until(async () => !(await api('GET', '/api/admin/problems')).json.items.some(p => p.by.id === vera.id && p.waiting), 10000, 'очередь очищена')
  need(got.length === count + 1, 'и то, что ждало, уже не уйдёт')
  await api('PATCH', '/api/admin/settings', { problemsToDevelopers: true })

  const fault = { kind: 'TypeError', message: 'Не играет «Стеклянный парус проверки» на https://kino.example.org', frames: [{ file: '_nuxt/a.js', function: 'play', line: 1, column: 42 }], app: '1.1.0', screen: 'player' }
  const errors = () => got.filter(g => g.type === 'event')
  need(!(await anna('GET', '/api/me')).json.errors && (await anna('POST', '/api/errors', fault)).status === 204, 'ошибки сами не уходят, пока админ не включил')
  undo.push(() => api('PATCH', '/api/admin/settings', { errorsToDevelopers: false }))
  undo.push(() => api('PATCH', '/api/admin/settings', { addressToDevelopers: false }))
  await api('PATCH', '/api/admin/settings', { errorsToDevelopers: true, addressToDevelopers: true })
  need((await anna('GET', '/api/me')).json.errors, 'включил — приложения об этом знают')
  await vera('PATCH', '/api/me/settings', { shareProblems: false })
  await vera('POST', '/api/errors', fault)
  await anna('POST', '/api/errors', fault)
  await until(() => errors().length > 0, 10000, 'ошибка в Sentry')
  const [e] = errors()
  need(errors().length === 1 && e.release === 'dalycinema@1.1.0' && e.exception.values[0].stacktrace.frames[0].filename === 'app:///_nuxt/a.js', 'ошибка с версией и строкой, у выключившего — нет')
  need(e.tags['server.id'] === got[0].tags['server.id'] && e.tags['server.url'] === new URL(env.DALYCINEMA_PUBLIC_URL).origin, 'админ разрешил — виден и адрес сервера')
  need(!/парус|example/i.test(JSON.stringify(e)), `в ошибке нет личного: ${e.exception.values[0].value}`)

  need((await boris('GET', '/api/admin/problems')).status === 403, 'чужие сообщения видит только администратор')
  need((await api('GET', '/api/admin/overview')).json.attention.some(a => a.kind === 'problems' && a.link === '/admin/problems'), 'обзор о них напоминает')
  await api('POST', `/api/admin/problems/${(await mine()).id}/resolve`)
  need(!(await mine()) && (await mine('?all=true')).resolvedAt, '«Разобрано» убирает сообщение из списка')
  for (let i = 0; i < 2; i++) await boris('POST', '/api/problems', { text: 'Ещё' })
  need((await boris('POST', '/api/problems', { text: 'Ещё' })).status === 429, 'четвёртое за минуту — 429')
}
finally {
  for (const f of undo) await f()
  inbox.close()
}

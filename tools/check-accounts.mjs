// Свои аккаунты вживую: первый запуск, приглашение, вход, смена пароля и ссылка для нового.
// Нужен пустой сервер без провайдера входа: база свежая, людей в ней нет.
import { env, need, sql } from './lab.mjs'

const base = (process.argv[2] ?? env.DALYCINEMA_PUBLIC_URL).replace(/\/$/, '')
async function call(method, path, body, token, headers = {}) {
  const r = await fetch(base + path, { method, headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }), ...headers }, body: body && JSON.stringify(body) })
  const text = await r.text()
  const json = text.startsWith('{') || text.startsWith('[') ? JSON.parse(text) : null
  return { status: r.status, json: json?.error ?? json, cookie: r.headers.get('set-cookie') ?? '' }
}
// Прошлый прогон и люди, которых завели другие проверки
sql('DELETE FROM users')
const device = { platform: 'ios', name: 'Проверка' }

let m = (await call('GET', '/api/auth/methods')).json
need(m.accounts && m.setup && m.local && !m.oidc, 'пустой сервер без провайдера зовёт создать администратора')
need((await call('POST', '/api/auth/setup', { login: 'мира', password: 'коротко' })).json.field === 'password', 'короткий пароль не принят')
need((await call('POST', '/api/auth/setup', { login: 'м р', password: 'длинный-пароль' })).json.field === 'login', 'имя с пробелом не принято')
need((await call('POST', '/api/auth/setup', { login: 'мира', password: 'длинный-пароль' }, null, { origin: 'https://evil.example' })).status === 403, 'чужой сайт администратора не создаст')
const two = await Promise.all(['Мира', 'мира2'].map(login => call('POST', '/api/auth/setup', { name: '', login, password: 'длинный-пароль', language: 'uk' })))
need(two.filter(r => r.status === 200).length === 1 && two.some(r => r.status === 409), 'из двух одновременных администратором стал один')
const first = two.find(r => r.status === 200)
need(first.cookie.includes('HttpOnly') && first.json.token, 'он сразу вошёл')
const admin = first.json.token
const login = (await call('GET', '/api/me', null, admin)).json.login
need((await call('GET', '/api/me', null, admin)).json.roles.includes('admin'), 'у него права администратора')
m = (await call('GET', '/api/auth/methods')).json
need(!m.setup && m.language === 'uk', 'мастер закрылся, язык описаний запомнен')
need((await call('POST', '/api/auth/setup', { login: 'чужой', password: 'длинный-пароль' })).json.code === 'already_set_up', 'второго администратора мастер не заводит')

const invite = (await call('POST', '/api/admin/invites', { name: 'Друзья', roles: ['viewer'], uses: 1 }, admin)).json
const code = invite.url.split('/').pop()
need((await call('POST', `/api/invites/${code}/account`, { login: login.toUpperCase(), password: 'длинный-пароль' })).json.field === 'login', 'занятое имя не отдаётся и большими буквами')
const lev = await call('POST', `/api/invites/${code}/account`, { name: 'Лев', login: 'Lev', password: 'пароль-Льва' })
const me = (await call('GET', '/api/me', null, lev.json.token)).json
need(me.name === 'Лев' && me.login === 'lev' && me.roles.join() === 'viewer', 'по приглашению заводится аккаунт с доступом')
need((await call('POST', `/api/invites/${code}/account`, { login: 'oscar', password: 'длинный-пароль' })).status === 404 && sql("SELECT count(*) FROM logins WHERE login = 'oscar'") === '0', 'использованное приглашение аккаунта не оставляет')

const enter = (login, password) => call('POST', '/api/auth/local', { login, password, ...device })
need((await enter(' LEV ', 'пароль-Льва')).status === 200, 'вход по имени, большие буквы не важны')
need((await enter('lev', 'не тот')).json.code === 'wrong_login' && (await enter('nobody', 'не тот')).json.code === 'wrong_login', 'чужое имя и неверный пароль отвечают одинаково')
need(!sql("SELECT password FROM logins WHERE login = 'lev'").includes('пароль'), 'в базе только хеш')

need((await call('PUT', '/api/me/password', { current: 'не тот', password: 'новый-пароль' }, lev.json.token)).json.field === 'current', 'без нынешнего пароля новый не поставить')
const other = (await enter('lev', 'пароль-Льва')).json.token
need((await call('PUT', '/api/me/password', { current: 'пароль-Льва', password: 'новый-пароль' }, lev.json.token)).status === 204, 'пароль сменился')
need((await call('GET', '/api/me', null, lev.json.token)).status === 200 && (await call('GET', '/api/me', null, other)).status === 401, 'остальные входы закрыты, этот остался')

need((await call('POST', `/api/admin/users/${me.id}/password-link`, {}, lev.json.token)).status === 403, 'ссылку создаёт только администратор')
const old = (await call('POST', `/api/admin/users/${me.id}/password-link`, {}, admin)).json.url.split('/').pop()
const link = (await call('POST', `/api/admin/users/${me.id}/password-link`, {}, admin)).json.url.split('/').pop()
need((await call('GET', `/api/auth/link/${old}`)).status === 404, 'новая ссылка отменяет прежнюю')
need((await call('GET', `/api/auth/link/${link}`)).json.login === 'lev', 'ссылка говорит, чей это аккаунт')
const back = await call('POST', `/api/auth/link/${link}`, { password: 'третий-пароль', ...device })
need(back.status === 200 && (await call('GET', '/api/me', null, lev.json.token)).status === 401, 'по ссылке ставится пароль, прежние входы закрыты')
need((await call('POST', `/api/auth/link/${link}`, { password: 'четвёртый-пароль' })).status === 404, 'ссылка одноразовая')
need((await call('GET', `/api/admin/users/${me.id}`, null, admin)).json.login === 'lev', 'администратор видит имя для входа')
console.log('Свои аккаунты: всё работает')

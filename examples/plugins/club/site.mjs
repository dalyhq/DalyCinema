#!/usr/bin/env node
// Сайт киноклуба для примера: вход по OAuth 2 с PKCE, вход по коду с экрана и две страницы API. Всё живёт в памяти.
//   node site.mjs [порт]
import { createHash, randomBytes } from 'node:crypto'
import http from 'node:http'

const port = Number(process.argv[2] ?? 4545)
const word = () => randomBytes(12).toString('hex')
const [codes, devices, access, refresh, marks] = [new Map(), new Map(), new Map(), new Map(), new Map()]
const HOUR = 3600
const tokens = (name) => {
  const [a, r] = [word(), word()]
  access.set(a, { name, until: Date.now() + HOUR * 1000 }); refresh.set(r, name)
  return { access_token: a, refresh_token: r, expires_in: HOUR, token_type: 'Bearer' }
}
const safe = s => String(s ?? '').replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`)
const page = (title, fields) => `<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width"><title>Киноклуб</title>
<style>body{font:17px system-ui;max-width:360px;margin:15vh auto;padding:0 20px}input,button{font:inherit;padding:12px;width:100%;box-sizing:border-box;margin-top:12px}</style>
<h1>${title}</h1><form method=post>${fields}</form>`
const NAME = '<input name=name placeholder="Ваше имя" required><button>Разрешить</button>'

const grant = {
  authorization_code(f) {
    const c = codes.get(f.code)
    codes.delete(f.code)
    const right = c && c.back === f.redirect_uri && createHash('sha256').update(f.code_verifier ?? '').digest('base64url') === c.challenge
    return right ? tokens(c.name) : { error: 'invalid_grant' }
  },
  refresh_token(f) {
    const name = refresh.get(f.refresh_token)
    refresh.delete(f.refresh_token)
    return name ? tokens(name) : { error: 'invalid_grant' }
  },
  'urn:ietf:params:oauth:grant-type:device_code'(f) {
    const d = devices.get(f.device_code)
    return !d ? { error: 'expired_token' } : d.name ? (devices.delete(f.device_code), tokens(d.name)) : { error: 'authorization_pending' }
  },
}

http.createServer(async (q, r) => {
  const u = new URL(q.url, `http://127.0.0.1:${port}`)
  let text = ''
  for await (const c of q) text += c
  const form = Object.fromEntries(new URLSearchParams(text))
  const json = (body, status = 200) => r.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(body))
  const html = body => r.writeHead(200, { 'content-type': 'text/html' }).end(body)
  const post = q.method === 'POST'
  const ask = Object.fromEntries(u.searchParams)

  if (u.pathname === '/authorize') {
    if (ask.client_id !== 'dalycinema' || ask.code_challenge_method !== 'S256' || !ask.redirect_uri) return r.writeHead(400).end('это не наше приложение')
    if (!post) return html(page('Пустить DalyCinema?', NAME))
    const code = word()
    codes.set(code, { name: form.name, back: ask.redirect_uri, challenge: ask.code_challenge })
    const back = new URL(ask.redirect_uri)
    back.search = new URLSearchParams({ ...Object.fromEntries(back.searchParams), code, state: ask.state })
    return r.writeHead(303, { location: back.href }).end()
  }
  if (u.pathname === '/device') {
    const [code, shown] = [word(), word().slice(0, 6).toUpperCase()]
    devices.set(code, { shown })
    return json({ device_code: code, user_code: shown, verification_uri: `${u.origin}/enter`, interval: 1, expires_in: 600 })
  }
  if (u.pathname === '/enter') {
    if (!post) return html(page('Код с экрана', `<input name=code placeholder="Код" value="${safe(ask.code)}" required>${NAME}`))
    const d = [...devices.values()].find(x => x.shown === form.code?.trim().toUpperCase())
    if (d) d.name = form.name
    return html(page(d ? 'Готово, вернитесь к экрану' : 'Такого кода нет', ''))
  }
  if (u.pathname === '/token') { const a = grant[form.grant_type]?.(form) ?? { error: 'unsupported_grant_type' }; return json(a, a.error ? 400 : 200) }
  if (u.pathname === '/revoke') { access.delete(form.token); refresh.delete(form.token); return json({}) }

  const me = access.get((q.headers.authorization ?? '').replace(/^Bearer /, ''))
  if (!me || me.until < Date.now()) return json({ error: 'нужен вход' }, 401)
  const mine = marks.get(me.name) ?? marks.set(me.name, new Map()).get(me.name)
  if (u.pathname === '/api/me') return json({ name: me.name, marks: [...mine.values()] })
  if (u.pathname === '/api/marks' && post) { const m = JSON.parse(text); mine.set(m.id, m.title); return json({}) }
  json({ error: 'нет такой страницы' }, 404)
}).listen(port, '127.0.0.1', () => console.log(`Киноклуб: http://127.0.0.1:${port}`))

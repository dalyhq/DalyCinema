#!/usr/bin/env node
// Заготовка для форумов на живом сервере: пример examples/plugins/forum и его выдуманный сайт. Без интернета.
// Нужны cargo с целью wasm32-unknown-unknown, свободный порт 4546 и настройка сервера DALYCINEMA_PLUGINS_HOME=true.
//   node tools/check-forum.mjs [http://localhost:8500]
import { execFileSync, spawn } from 'node:child_process'
import { readFileSync, realpathSync } from 'node:fs'
import { join } from 'node:path'
import { client, env, need, root, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const home = realpathSync(join(root, 'examples')) + '/plugins'
const undo = []
let failed = false
try {
  execFileSync('cargo', ['build', '-q', '--release', '--target', 'wasm32-unknown-unknown', '-p', 'forum'], { cwd: home })
  const wasm = readFileSync(join(home, 'target/wasm32-unknown-unknown/release/forum.wasm'))
  const site = spawn('node', [join(home, 'forum/site.mjs')], { stdio: 'ignore' })
  undo.push(async () => { site.kill() })
  await until(() => fetch('http://127.0.0.1:4546/').then(r => r.ok, () => false), 5000, 'сайт примера')
  need(site.exitCode === null, 'сайт примера запущен')

  const api = await client(base)
  const login = await fetch(`${base}/api/auth/password`, { method: 'POST', headers: { 'content-type': 'application/json', 'origin': env.DALYCINEMA_PUBLIC_URL }, body: JSON.stringify({ password: env.DALYCINEMA_ADMIN_PASSWORD }) })
  const cookie = login.headers.getSetCookie().map(c => c.split(';')[0]).join('; ')
  const offer = await (await fetch(`${base}/api/admin/plugins/inspect`, { method: 'POST', headers: { cookie, 'origin': env.DALYCINEMA_PUBLIC_URL, 'content-type': 'application/wasm' }, body: wasm })).json()
  const p = (await api('POST', '/api/admin/plugins', { token: offer.token })).json
  undo.unshift(() => api('DELETE', `/api/admin/plugins/${p.id}`))
  await api('PATCH', `/api/admin/plugins/${p.id}`, { home: true, enabled: true })
  const enter = body => api('PUT', `/api/admin/plugins/${p.id}/account`, { way: 'password', ...body }).then(r => r.json, e => e.message)
  need((await enter({ login: 'Мира', password: 'не тот' })).includes?.('неверны'), 'неверный пароль: видно, что сказал сайт')
  need(/код/i.test(await enter({ login: 'saito', password: 'маяк' })), 'сайт спросил одноразовый код')
  need((await enter({ login: 'saito', password: 'маяк', code: '1234' })).account?.state === 'connected', 'с кодом вошёл')

  const source = (await api('GET', '/api/admin/indexers')).json.find(i => i.pluginId === p.id)
  const attempt = async q => (await api('POST', `/api/admin/indexers/${source.id}/try`, { q })).json
  const found = await attempt('маяк')
  need(found.ok && found.good + found.bad === 12, `две страницы, двенадцать раздач: подошло ${found.good}, нет ${found.bad}, запросов ${found.steps.length}`)
  const all = (await api('GET', `/api/releases?q=${encodeURIComponent('северный ветер')}`)).json.items
  need(all.length === 12 && all.every(r => r.title.startsWith('Северный ветер') && r.sizeBytes > 0 && r.seeders > 0 && r.publishedAt), `кодировка, размер, раздающие и дата прочитаны: «${all[0].title}»`)
  const none = await attempt('такого тут нет')
  need(none.ok && none.good + none.bad === 0, 'ничего не нашлось — это не ошибка')
  const inside = (await api('POST', '/api/downloads/inspect', { source: all[0].source })).json
  need(/^[0-9a-f]{40}$/.test(inside.infoHash) && inside.files.length === 2, `файл .torrent получен после входа: ${inside.files.map(f => f.path)}`)
}
catch (e) { failed = true; console.error('✗', e.message) }
for (const u of undo) await Promise.resolve().then(u).catch(e => { failed = true; console.error('✗ уборка:', e.message) })
process.exit(failed ? 1 : 0)

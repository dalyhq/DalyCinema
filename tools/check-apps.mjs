// Раздача приложений: что показано, какой файл последний, короткие адреса, докачка, чужие имена и пути, выпуски с GitHub.
// Сервер поднимает сама — на базе из .env, со своей папкой данных.
//   node tools/check-apps.mjs [порт, по умолчанию 8501] [путь к dalycinema]
import { spawn } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { once } from 'node:events'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { isDeepStrictEqual } from 'node:util'
import { client, env, need, root, sleep, until } from './lab.mjs'

const port = Number(process.argv[2] ?? 8501)
const bin = process.argv[3] ?? join(root, 'target/debug/dalycinema')
const base = `http://localhost:${port}`
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-apps-'))
const dir = join(tmp, 'data/apps')
const site = join(tmp, 'site')
const STORE = 'https://apps.apple.com/app/id0000000000'
let server = null

function start(more = {}) {
  server = spawn(bin, { cwd: tmp, stdio: 'ignore', env: { ...process.env, ...env, DALYCINEMA_LISTEN: `127.0.0.1:${port}`, DALYCINEMA_DATA_DIR: join(tmp, 'data'), DALYCINEMA_APPS_DIR: '', DALYCINEMA_APP_STORE_URL: 'off', DALYCINEMA_RELEASES: 'off', DALYCINEMA_STATIC_DIR: site, DALYCINEMA_DOWNLOADS: 'false', DALYCINEMA_CATALOGS: 'false', ...more } })
  return until(() => server.exitCode !== null || fetch(`${base}/api/health`).then(r => r.ok, () => false), 20000, 'сервер')
}
async function stop() {
  if (!server || server.exitCode !== null) return
  const done = once(server, 'exit')
  server.kill()
  await done
}
/** Адрес уходит как есть: fetch сам убрал бы из него «..» */
const raw = path => new Promise((done, fail) => { http.get({ host: '127.0.0.1', port, path }, (r) => { const all = []; r.on('data', d => all.push(d)); r.on('end', () => done({ status: r.statusCode, body: Buffer.concat(all) })) }).on('error', fail) })
const sum = data => createHash('sha256').update(data).digest('hex')
const list = async () => (await fetch(`${base}/api/apps`)).json()
const go = async path => { const r = await fetch(base + path, { redirect: 'manual' }); return { status: r.status, to: r.headers.get('location'), cache: r.headers.get('cache-control') } }

/** Подменный GitHub: выпуск из трёх файлов, отдаёт их не спеша и по требованию портит */
async function github() {
  const big = randomBytes(3_000_000)
  const state = { tag: 'v98.7', slow: 0, cut: 0, spoil: false, asked: {}, store: 0, modified: 0, down: false }
  const files = { 'DalyCinema-98.7-5.exe': big, 'DalyCinema-98.7-5.apk': Buffer.from('телефон'), 'DalyCinema-98.7-5.dmg': Buffer.from('без суммы'), 'install.sh': Buffer.from('#!/bin/sh') }
  files['signatures.json'] = Buffer.from(JSON.stringify({ 'DalyCinema-98.7-5.exe': 'cG9kcGlz' }))
  const fake = http.createServer(async (q, r) => {
    const url = new URL(q.url, 'http://x')
    if (state.down) return r.writeHead(503).end()
    if (url.pathname === '/lookup') return r.end(`\n${JSON.stringify({ resultCount: url.searchParams.get('id') ? state.store : 9 })}`)
    if (url.pathname === '/repos/sample/cinema/releases/latest') {
      if (q.headers['if-none-match'] === `"${state.tag}"`) { state.modified++; return r.writeHead(304).end() }
      return r.writeHead(200, { etag: `"${state.tag}"` }).end(JSON.stringify({ tag_name: state.tag, html_url: `${at}/${state.tag}`, published_at: '2026-12-01T10:00:00Z', assets: Object.entries(files).map(([name, d]) => ({ name, size: d.length, digest: name.endsWith('.dmg') ? null : `sha256:${sum(d)}`, browser_download_url: `${at}/files/${name}`, updated_at: '2026-12-01T10:00:00Z' })) }))
    }
    const name = url.pathname.replace('/files/', '')
    const from = Number(q.headers.range?.match(/\d+/)?.[0] ?? 0)
    ;(state.asked[name] ??= []).push(from)
    const data = state.spoil ? Buffer.alloc(files[name].length) : files[name]
    r.writeHead(from ? 206 : 200, { 'content-length': data.length - from })
    for (let i = from; i < data.length; i += 200_000) {
      if (state.cut && i >= state.cut) { state.cut = 0; return r.destroy() }
      r.write(data.subarray(i, i + 200_000))
      if (state.slow) await sleep(state.slow)
    }
    r.end()
  })
  fake.listen(0, '127.0.0.1')
  await once(fake, 'listening')
  const at = `http://127.0.0.1:${fake.address().port}`
  const on = { DALYCINEMA_RELEASES: 'sample/cinema', DALYCINEMA_GITHUB_URL: at, DALYCINEMA_ITUNES_URL: at, DALYCINEMA_APP_STORE_URL: '' }
  const exe = `${base}/api/apps/DalyCinema-98.7-5.exe`
  const kept = join(tmp, 'data/releases')
  try {
    await start(on)
    const { apps, appStore } = await until(async () => { const l = await list(); return l.apps.some(a => a.version === '98.7') && l }, 10000, 'выпуск с GitHub')
    need(isDeepStrictEqual(apps.map(a => [a.platform, a.version]), [['android', '98.7'], ['quest', '9.0'], ['windows', '98.7']]), 'новее — с GitHub, а чего там нет или нечем проверить — из своей папки')
    need(apps[2].sha256 === sum(big) && apps[2].signature === 'cG9kcGlz' && apps[2].publishedAt === '2026-12-01T10:00:00Z' && !JSON.stringify(apps).includes(at), 'сумма и подпись — из выпуска, адреса GitHub не видно')
    need(appStore === null, 'в App Store приложения ещё нет — сайт его и не предлагает')
    const sys = (await (await client(base))('GET', '/api/admin/system')).json
    need(sys.update.version === '98.7' && sys.update.url === `${at}/v98.7` && sys.apps.releases === 'sample/cinema', 'администратор видит новую версию')
    const over = (await (await client(base))('GET', '/api/admin/overview')).json.attention.find(a => a.kind === 'update')
    need(over?.text.includes('98.7') && over.link === '/admin/system', 'и строку о ней в «Обзоре»')

    need((await fetch(exe, { method: 'HEAD' })).headers.get('content-length') === String(big.length) && !state.asked['DalyCinema-98.7-5.exe'], 'за размером на GitHub не ходят')
    // Обрыв на середине, трое ждут один файл, один просит с места
    Object.assign(state, { slow: 60, cut: 1_000_000 })
    const began = Date.now()
    const [first, , third, tail] = await Promise.all([fetch(exe).then(async (r) => { const wait = Date.now() - began; return { wait, status: r.status, size: r.headers.get('content-length'), name: r.headers.get('content-disposition'), data: Buffer.from(await r.arrayBuffer()), all: Date.now() - began } }), fetch(exe).then(r => r.body.cancel()), fetch(exe).then(async r => Buffer.from(await r.arrayBuffer())), fetch(exe, { headers: { range: 'bytes=2000000-' } }).then(async r => ({ status: r.status, range: r.headers.get('content-range'), data: Buffer.from(await r.arrayBuffer()) }))])
    need(first.data.equals(big) && third.equals(big) && first.size === String(big.length) && first.name.includes('DalyCinema-98.7-5.exe'), 'файл дошёл целым, хотя связь рвалась')
    need(first.wait < first.all / 2, `отдавать начал, не дожидаясь конца: ${first.wait} из ${first.all} мс`)
    need(tail.status === 206 && tail.range === `bytes 2000000-2999999/${big.length}` && tail.data.equals(big.subarray(2_000_000)), 'докачка с места, пока файл ещё идёт')
    need(isDeepStrictEqual(state.asked['DalyCinema-98.7-5.exe'], [0, 1_000_000]), 'на GitHub сходили один раз и продолжили с места обрыва')
    state.down = true
    need(Buffer.from(await (await fetch(exe)).arrayBuffer()).equals(big) && (await list()).apps[2].signature === 'cG9kcGlz', 'дальше файл отдаётся со своего диска')
    need((await fetch(`${base}/api/apps/DalyCinema-98.7-5.apk`)).status === 503, 'GitHub не отвечает — честная ошибка')
    state.down = false
    state.spoil = true
    const bad = await fetch(`${base}/api/apps/DalyCinema-98.7-5.apk`).then(async r => (r.ok ? r.arrayBuffer().then(() => 'целый', () => 'обрыв') : 'ошибка'))
    need(bad !== 'целый' && !existsSync(join(kept, 'DalyCinema-98.7-5.apk')) && !readdirSync(kept).some(f => f.endsWith('.part')), `подменённый файл целым не выглядит и не остаётся: ${bad}`)
    state.spoil = false
    need(await (await fetch(`${base}/api/apps/DalyCinema-98.7-5.apk`)).text() === 'телефон', 'со второго раза — настоящий')

    // ─── Без интернета, а потом — новый выпуск ───
    await stop()
    state.down = true
    await start(on)
    need((await list()).apps.find(a => a.platform === 'windows').signature === 'cG9kcGlz', 'после перезапуска без связи скачанное на месте')
    await stop()
    Object.assign(state, { down: false, tag: 'v98.8', slow: 0, store: 1 })
    for (const v of ['98.8', '98.9']) {
      files[`DalyCinema-${v}-6.exe`] = Buffer.from(`программа ${v}`)
      await stop()
      await start(on)
      const l = await until(async () => { const l = await list(); return l.apps.some(a => a.version === v) && l.appStore && l }, 10000, v)
      need(l.appStore.startsWith('https://apps.apple.com/app/id') && await (await fetch(`${base}/windows`)).text() === `программа ${v}`, `${v} вышла — раздаётся она, а App Store появился сам`)
    }
    need(await until(() => isDeepStrictEqual(readdirSync(kept).filter(f => f.endsWith('.exe')).sort(), ['DalyCinema-98.8-6.exe', 'DalyCinema-98.9-6.exe']), 5000, 'уборка'), 'старые сборки убраны, прошлая осталась')
  }
  finally {
    fake.closeAllConnections()
    fake.close()
  }
}

try {
  mkdirSync(site, { recursive: true })
  writeFileSync(join(site, '200.html'), '<!doctype html><title>сайт</title>')
  await start()

  // ─── Папки ещё нет ───
  need(isDeepStrictEqual(await list(), { apps: [], appStore: null }), 'без папки список пуст, и это не ошибка')
  for (const path of ['/apk', '/quest', '/windows', '/mac']) need(isDeepStrictEqual(await go(path), { status: 302, to: '/apps', cache: 'no-store' }), `${path} без файла ведёт на страницу приложений`)
  need((await (await fetch(`${base}/apps`)).text()).includes('сайт'), 'страницу /apps отдаёт сайт')
  const admin = await client(base)
  const empty = (await admin('GET', '/api/admin/system')).json.apps
  need(empty.dir.endsWith('/data/apps') && !empty.items.length, 'администратор видит, куда класть файлы')

  // ─── Последняя сборка ───
  mkdirSync(dir, { recursive: true })
  const apk = randomBytes(300_000)
  const put = (name, data = 'старое') => writeFileSync(join(dir, name), data)
  put('DalyCinema-1.10-202601010000.apk', apk)
  put('DalyCinema-1.9-202612310000.apk')
  put('DalyCinema-1.10-9.apk')
  put('DalyCinema-1.1-202612241830.exe', 'программа')
  put('DalyCinema-9.9-1.dmg', '')
  put('DalyCinema-9.9-1.dmg.part')
  put('app-release.apk')
  mkdirSync(join(dir, 'DalyCinema-9.9-2.dmg'))
  writeFileSync(join(tmp, 'data/secret.apk'), 'секрет')
  const { apps } = await list()
  need(isDeepStrictEqual(apps.map(a => [a.platform, a.version, a.build, a.sizeBytes, a.minOs]), [['android', '1.10', '202601010000', apk.length, '8.0'], ['windows', '1.1', '202612241830', 18, '10']]), '1.10 новее 1.9, сборка — числом, пустое, недописанное и чужое не показано')
  need(apps.every(a => /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/.test(a.publishedAt)) && !JSON.stringify(await list()).includes(tmp), 'дата есть, пути на сервере — нет')
  need(isDeepStrictEqual((await admin('GET', '/api/admin/system')).json.apps.items, apps), 'администратору — то же самое')
  need(apps[0].sha256 === sum(apk) && apps[0].signature === null, 'сумма посчитана, а подписи нет: её никто не положил')
  put(`${apps[0].file}.sig`, 'cG9kcGlz\n')
  need((await list()).apps[0].signature === 'cG9kcGlz', 'подпись берётся из файла рядом')

  // ─── Файл ───
  const url = `${base}/api/apps/${apps[0].file}`
  const whole = await fetch(url, { headers: { 'accept-encoding': 'gzip, br' } })
  need(Buffer.from(await whole.arrayBuffer()).equals(apk) && !whole.headers.get('content-encoding') && whole.headers.get('content-length') === String(apk.length), 'файл приходит целым и без сжатия')
  need(whole.headers.get('content-type') === 'application/vnd.android.package-archive' && whole.headers.get('content-disposition') === `attachment; filename="${apps[0].file}"`, 'тип и имя верные')
  const rest = await fetch(url, { headers: { range: 'bytes=200000-' } })
  need(rest.status === 206 && rest.headers.get('content-range') === `bytes 200000-299999/${apk.length}` && Buffer.from(await rest.arrayBuffer()).equals(apk.subarray(200_000)), 'докачка с места')
  need((await fetch(url, { method: 'HEAD' })).headers.get('content-length') === String(apk.length), 'размер узнают и без скачивания')
  need((await fetch(`${base}/api/apps/DalyCinema-1.9-202612310000.apk`)).status === 200, 'прошлую сборку ещё можно докачать')
  for (const path of ['app-release.apk', 'DalyCinema-9.9-1.dmg', 'DalyCinema-9.9-2.dmg', 'DalyCinema-9.9-1.dmg.part', '../secret.apk', '..%2Fsecret.apk', '%2e%2e%2fsecret.apk', '..%5Csecret.apk', '%2Fetc%2Fpasswd', 'DalyCinema-1.10-9.apk%00']) {
    const r = await raw(`/api/apps/${path}`)
    need(r.status >= 400 && !r.body.includes('секрет'), `не отдаётся: ${path}`)
  }

  // ─── Короткие адреса ───
  need(isDeepStrictEqual(await go('/apk'), { status: 302, to: `/api/apps/${apps[0].file}`, cache: 'no-store' }), '/apk ведёт на последний файл')
  need((await go('/windows')).to === `/api/apps/${apps[1].file}` && (await go('/mac')).to === '/apps', '/windows — на свой, /mac пока ждёт')
  need(Buffer.from(await (await fetch(`${base}/apk`)).arrayBuffer()).equals(apk), 'по короткому адресу файл скачивается сразу')
  put('DalyCinema-1.11-1.apk', 'новое')
  need((await go('/apk')).to.endsWith('/DalyCinema-1.11-1.apk'), 'новая сборка видна без перезапуска')

  put('DalyCinema-Quest-9.0-1.apk', 'шлем')
  need((await go('/quest')).to.endsWith('/DalyCinema-Quest-9.0-1.apk') && (await go('/apk')).to.endsWith('/DalyCinema-1.11-1.apk'), 'у шлема свой apk: телефону он не достаётся')
  need(isDeepStrictEqual((await list()).apps.map(a => a.platform), ['android', 'quest', 'windows']), 'в списке шлем — отдельной строкой')

  // ─── App Store ───
  await stop()
  await start({ DALYCINEMA_APP_STORE_URL: STORE, DALYCINEMA_APPS_DIR: join(tmp, 'нет такой') })
  need(isDeepStrictEqual(await list(), { apps: [], appStore: STORE }), 'своя папка и ссылка на App Store — из настроек')
  await stop()
  await start({ DALYCINEMA_APP_STORE_URL: 'https://apps.example.org/app/id1' })
  need(server.exitCode > 0, 'с чужой ссылкой вместо App Store сервер не запускается')
  await start({ DALYCINEMA_RELEASES: 'example.org' })
  need(server.exitCode > 0, 'и с непонятным репозиторием — тоже')

  await github()
  console.log('Приложения раздаются как надо')
}
finally {
  await stop()
  rmSync(tmp, { recursive: true, force: true })
}

#!/usr/bin/env node
// Помощник автора плагинов.
//   node tools/plugin.mjs new <имя> [папка]              завести плагин из заготовки
//       --oauth — со входом через сайт, --forum — источник с форума или трекера: останется описать сайт
//   node tools/plugin.mjs build [папка]                  собрать файл .wasm
//   node tools/plugin.mjs watch [папка] [адрес сервера]  собирать, ставить на сервер и проверять при каждом сохранении
// Нужна цель wasm32-unknown-unknown: rustup target add wasm32-unknown-unknown
import { spawn, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { cpSync, existsSync, mkdirSync, readFileSync, watch as follow, writeFileSync } from 'node:fs'
import { homedir, hostname } from 'node:os'
import { basename, dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const [oauth, forum] = ['--oauth', '--forum'].map(a => process.argv.includes(a))
const [what, ...rest] = process.argv.slice(2).filter(a => !['--oauth', '--forum'].includes(a))
const stop = (text) => { console.error(text); process.exit(1) }

function create(name, folder = name) {
  if (!/^[a-z][a-z0-9-]{1,63}$/.test(name ?? '')) stop('имя — латиница, цифры и дефис, например open-films')
  if (oauth && forum) stop('--oauth и --forum вместе не бывают: выберите одну заготовку')
  const dir = resolve(folder)
  if (existsSync(dir)) stop(`папка ${dir} уже есть`)
  const from = join(root, 'examples/plugins', oauth ? 'club' : forum ? 'forum' : 'template')
  mkdirSync(dir, { recursive: true })
  for (const f of ['src', 'site.mjs']) if (existsSync(join(from, f))) cpSync(join(from, f), join(dir, f), { recursive: true })
  const type = name.split('-').map(w => w[0].toUpperCase() + w.slice(1)).join('')
  const lib = join(dir, 'src/lib.rs')
  // Шапка заготовки — о ней самой
  const code = readFileSync(lib, 'utf8').replace(/^(\/\/!.*\n)+/, '')
  // У форума имя типа остаётся своим: `Forum` уже занято набором
  const own = forum ? code : code.replaceAll(oauth ? /\bClub\b/g : 'Template', type)
  writeFileSync(lib, own.replace(/"(template|club|forum)", "[^"]+"/, `"${name}", "${type}"`))
  const kit = relative(dir, join(root, 'crates/plugin'))
  writeFileSync(join(dir, 'Cargo.toml'), `[package]
name = "${name}"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
dalycinema-plugin = { path = "${kit}" }
${oauth ? 'serde = { version = "1", features = ["derive"] }\n' : ''}
[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
panic = "abort"
strip = true

[workspace]
`)
  writeFileSync(join(dir, '.gitignore'), 'target/\n')
  console.log(`Готово: ${dir}\nДальше: node ${relative(process.cwd(), fileURLToPath(import.meta.url))} watch ${folder}${oauth || forum ? `\nСайт для пробы: node ${relative(process.cwd(), join(dir, 'site.mjs'))}` : ''}`)
}

const TARGET = 'wasm32-unknown-unknown'
/** Собирает плагин и возвращает его файл. Ошибки компилятора видны как есть. */
async function build(dir) {
  // Внутри репозитория сервера закреплена своя версия Rust, а цель для плагинов стоит у обычной
  const env = { ...process.env, RUSTUP_TOOLCHAIN: process.env.RUSTUP_TOOLCHAIN ?? 'stable' }
  const cargo = spawn('cargo', ['build', '--release', '--quiet', '--target', TARGET], { cwd: dir, env, stdio: 'inherit' })
  if (await new Promise((r, fail) => cargo.once('exit', r).once('error', fail)) !== 0) return null
  const meta = JSON.parse(spawnSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], { cwd: dir, env, encoding: 'utf8', maxBuffer: 64 << 20 }).stdout)
  const own = meta.packages.find(p => dirname(p.manifest_path) === dir)
  if (!own) stop(`в ${dir} нет плагина`)
  const file = join(meta.target_directory, TARGET, 'release', `${own.name.replaceAll('-', '_')}.wasm`)
  return { file, data: readFileSync(file) }
}

/** Ключ устройства лежит у вас дома и открывает только тот сервер, что его выдал. */
async function enter(base) {
  const box = join(homedir(), '.config/dalycinema/plugin-tokens.json')
  const kept = existsSync(box) ? JSON.parse(readFileSync(box, 'utf8')) : {}
  const ask = async (path, token, body, type = 'application/json') => {
    const r = await fetch(base + path, { method: body === undefined ? 'GET' : 'POST', headers: { ...(token && { authorization: `Bearer ${token}` }), ...(body !== undefined && { 'content-type': type }) }, body })
    const text = await r.text()
    let json = null
    try { json = JSON.parse(text) } catch { /* не JSON */ }
    return { ok: r.ok, status: r.status, json, text: json?.error?.message ?? text.slice(0, 300) }
  }
  let token = kept[base]
  if (!token || (await ask('/api/me', token)).status === 401) {
    const start = await ask('/api/auth/device/start', null, JSON.stringify({ name: `Плагины · ${hostname()}`, platform: 'plugin' }))
    if (!start.ok) stop(`сервер не пускает: ${start.text}`)
    console.log(`Откройте ${start.json.verifyUrl} и подтвердите вход администратором`)
    for (const end = Date.now() + start.json.expiresInMs; ;) {
      if (Date.now() > end) stop('код устарел, запустите ещё раз')
      await new Promise(r => setTimeout(r, start.json.intervalMs))
      const r = await ask('/api/auth/device/poll', null, JSON.stringify({ deviceCode: start.json.deviceCode }))
      if (r.json?.status === 'ok') { token = r.json.token; break }
      if (!r.ok) stop(`вход не удался: ${r.text}`)
    }
    mkdirSync(dirname(box), { recursive: true })
    writeFileSync(box, JSON.stringify({ ...kept, [base]: token }), { mode: 0o600 })
  }
  return (path, body, type) => ask(path, token, body, type)
}

/** Ставит файл и проверяет его. Настройки и включённость у обновления остаются. */
async function push(api, wasm) {
  const offer = await api('/api/admin/plugins/inspect', wasm.data, 'application/wasm')
  if (!offer.ok) return console.error(`✗ не принят: ${offer.text}`)
  const p = await api('/api/admin/plugins', JSON.stringify({ token: offer.json.token }))
  if (!p.ok) return console.error(`✗ не поставлен: ${p.text}`)
  const test = await api(`/api/admin/plugins/${p.json.id}/test`, '{}')
  const lines = (await api(`/api/admin/plugins/${p.json.id}/log?after=${encodeURIComponent(p.json.updatedAt)}`)).json ?? []
  for (const l of lines.reverse()) console.log(`  ${l.level}: ${l.text}`)
  const verdict = test.json?.ok ? `✓ проверка прошла${test.json.items ? `, нашлось: ${test.json.items.length}` : ''}` : `✗ ${test.json?.error ?? test.text}`
  console.log(`${verdict}${p.json.enabled ? '' : '. Плагин выключен: настройте и включите его в «Управление → Плагины»'}`)
}

async function watch(folder = '.', server = 'http://localhost:8500') {
  const dir = resolve(folder)
  const api = await enter(server.replace(/\/$/, ''))
  let [busy, again] = [false, false]
  const turn = async () => {
    if (busy) { again = true; return }
    busy = true
    do {
      again = false
      const from = Date.now()
      try {
        const wasm = await build(dir)
        if (wasm) { console.log(`собран за ${((Date.now() - from) / 1000).toFixed(1)} с, ${Math.round(wasm.data.length / 1024)} КБ`); await push(api, wasm) }
      } catch (e) { console.error(`✗ ${e.cause?.code === 'ECONNREFUSED' ? 'сервер не отвечает' : e.message}`) }
    } while (again)
    busy = false
  }
  // Редактор сохраняет файл в несколько приёмов
  let soon
  for (const at of ['src', 'Cargo.toml']) follow(join(dir, at), { recursive: at === 'src' }, () => { clearTimeout(soon); soon = setTimeout(turn, 200) })
  await turn()
  console.log('Жду правок, Ctrl+C — закончить')
}

if (what === 'new') create(...rest)
else if (what === 'build') {
  const wasm = await build(resolve(rest[0] ?? '.'))
  if (!wasm) process.exit(1)
  console.log(`${wasm.file}\n${Math.round(wasm.data.length / 1024)} КБ, sha256 ${createHash('sha256').update(wasm.data).digest('hex')}`)
} else if (what === 'watch') await watch(...rest)
else stop(`node tools/${basename(process.argv[1])} new <имя> [папка] [--oauth | --forum] | build [папка] | watch [папка] [адрес сервера]`)

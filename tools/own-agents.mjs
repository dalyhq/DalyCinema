// Личные агенты рядом с общим: часть проверки check-agent.mjs. Два человека, у одного из них два компьютера.
import { execFileSync, spawn } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { env, need, root, sleep, sql } from './lab.mjs'

export async function ownAgents({ base, tag, tmp, bin, undo, secrets, person, dial, hello, when, api, search, shared, sharedSource }) {
  const [anna, boris, guest] = [person(`Анна ${tag}`, 'viewer,finder'), person(`Борис ${tag}`, 'viewer,downloader'), person(`Гость ${tag}`, 'viewer')]
  const list = async who => (await who('GET', '/api/me/agents')).json
  const one = async (who, id) => (await list(who)).computers.find(c => c.id === id)
  const add = async (who, name) => { const c = (await who('POST', '/api/me/agents', { name })).json; secrets.push(c.token); return c }
  /** Соединение личного агента, которое само ничего не умеет: всё, что ему прислали, — в `got`. */
  const join_ = async (token, more = {}) => {
    const me = { got: [], open: true }
    const r = await dial(token, (op, body) => { if (op === 8) { me.open = false; me.code = body.length > 1 ? body.readUInt16BE(0) : 0 } else if (op === 1) me.got.push(JSON.parse(body)) })
    if (r.status !== 101) return { status: r.status }
    r.link.json(hello(more))
    await when(() => me.got.length || !me.open, 3000, 'приветствие личному агенту')
    return Object.assign(me, r)
  }
  const asked = (...all) => all.flatMap(a => a.got).filter(m => m.type !== 'welcome').length

  // ─── Право ───
  need((await list(anna)).allowed && (await list(boris)).allowed && !(await list(guest)).allowed && (await anna('GET', '/api/me')).json.ownAgent === true && (await guest('GET', '/api/me')).json.ownAgent === false, 'свой агент открыт тем, кто сам ищет раздачи')
  need((await guest('POST', '/api/me/agents', { name: 'Чужой' })).status === 403 && (await guest('POST', '/api/me/agents/code')).status === 403, 'остальным — нет')
  const seen = (await list(anna)).shared
  need(seen.online && Object.keys(seen).sort().join() === 'lastSeenAt,online', 'об общем компьютере видно только, на связи ли он')

  // ─── Два человека и общий сразу ───
  const [desk, note, his] = [await add(anna, 'Настольный'), await add(anna, 'Ноутбук'), await add(boris, 'Ноутбук')]
  need([desk, note, his].every(c => /^dca_[\w-]{40,}$/.test(c.token)) && !sql('SELECT string_agg(row_to_json(a)::text, \' \') FROM home_agent a;').includes(desk.token), 'у каждого компьютера свой токен, в базе — хеш')
  const [a1, a2, b1] = [await join_(desk.token), await join_(note.token), await join_(his.token)]
  need([a1, a2, b1].every(a => a.open && a.got[0].own === true) && (await api('GET', '/api/admin/agent')).json.online && shared.child.exitCode === null, 'три личных и общий на связи вместе, никто никого не вытеснил')
  const [hers, theirs] = [await list(anna), await list(boris)]
  need(hers.computers.map(c => c.name).join() === 'Настольный,Ноутбук' && hers.computers.every(c => c.online && c.os === 'test') && theirs.computers.length === 1, 'каждый видит только свои')
  const from = shared.done()
  const found = await search()
  const asBoris = await boris('GET', `/api/releases?q=${encodeURIComponent(`demo pier ${tag} own`)}&kind=series`)
  need(asked(a1, a2, b1) === 0, 'личным общий поиск не достался ни разу')
  need(found.items.some(i => i.indexer === sharedSource) && asBoris.status === 200 && asBoris.json.items.some(i => i.indexer === sharedSource), `общий источник отвечает всем (${asBoris.status})`)
  await when(() => shared.done(from) >= 2, 2000, 'запросы у общего агента')

  // ─── Чужого не тронуть ───
  need((await boris('DELETE', `/api/me/agents/${desk.id}`)).status === 404 && (await boris('PATCH', `/api/me/agents/${desk.id}`, { main: true })).status === 404 && a1.open, 'чужой компьютер не отключить и не выбрать')
  const status = async token => (await fetch(`${base}/api/agent/status`, { headers: { authorization: `Bearer ${token}` } })).json()
  need((await status(desk.token)).token.id === desk.id && (await status(his.token)).token.id === his.id, 'токен показывает только себя')

  // ─── Основной, имя и предел ───
  await anna('PATCH', `/api/me/agents/${note.id}`, { main: true, name: 'Ноутбук Анны' })
  need((await list(anna)).computers.map(c => `${c.name}:${c.main}`).join() === 'Ноутбук Анны:true,Настольный:false', 'основной — выбранный')
  const more = []
  for (let i = 0; i < 3; i++) more.push(await add(anna, `Ещё ${i}`))
  const sixth = await anna('POST', '/api/me/agents', { name: 'Лишний' })
  need(sixth.status === 409 && sixth.json.error.code === 'agents_limit', 'больше пяти не подключить')
  for (const c of more) await anna('DELETE', `/api/me/agents/${c.id}`)

  // ─── Отключить один ───
  await anna('DELETE', `/api/me/agents/${note.id}`)
  await when(() => !a2.open, 2000, 'обрыв отключённого')
  need(a1.open && b1.open && (await join_(note.token)).status === 401 && (await one(anna, desk.id)).online, 'отключение одного рвёт его связь сразу, остальные работают, токен мёртв')

  // ─── Настоящий агент по коду ───
  const { code } = (await anna('POST', '/api/me/agents/code')).json
  const file = join(tmp, 'own.json')
  const options = { env: { PATH: process.env.PATH, HOME: join(tmp, 'home'), DALYCINEMA_AGENT_CONFIG: file } }
  const cli = (...args) => { try { return { ok: true, text: execFileSync(bin, args, { ...options, stdio: 'pipe' }).toString() } } catch (e) { return { ok: false, text: String(e.stderr) } } }
  need(!cli('setup', base, 'AAAA-AAAA').ok && !existsSync(file), 'неверный код ничего не сохраняет')
  const paired = cli('setup', base, `${code.slice(0, 4)}-${code.slice(4)}`.toLowerCase())
  const { token } = JSON.parse(readFileSync(file, 'utf8'))
  secrets.push(token)
  need(paired.ok && !paired.text.includes(token), 'код меняется на токен, сам токен не показан')
  rmSync(file)
  need(!cli('setup', base, code).ok, 'второй раз код не срабатывает')
  writeFileSync(file, JSON.stringify({ server: base, token, homeNetwork: true, thisComputer: true, name: 'Мини' }), { mode: 0o600 })
  const run = spawn(bin, ['run'], options)
  undo.push(async () => { run.kill('SIGKILL') })
  const real = await when(async () => (await list(anna)).computers.find(c => c.id !== desk.id && c.online), 6000, 'агент по коду на связи')
  need(real.version && real.os, 'программа, подключённая кодом, на связи')

  // ─── Право забрали ───
  await api('PATCH', `/api/admin/users/${anna.id}`, { limits: { ownAgent: false } })
  await when(() => !a1.open, 2000, 'обрыв без права')
  await when(async () => !(await one(anna, real.id)).online, 4000, 'обрыв настоящего')
  need(b1.open && (await join_(desk.token)).status === 401 && !(await list(anna)).allowed && (await list(anna)).computers.length === 2, 'забрали право — связь рвётся сразу, токен не работает, другим не мешает')
  await api('PATCH', `/api/admin/users/${anna.id}`, { limits: { ownAgent: null } })
  const back = await join_(desk.token)
  need(back.open, 'вернули — тот же компьютер подключается снова')
  await api('PATCH', `/api/admin/users/${anna.id}`, { blocked: true })
  await when(() => !back.open, 2000, 'обрыв заблокированного')
  await api('PATCH', `/api/admin/users/${anna.id}`, { blocked: false })
  run.kill()
  rmSync(file, { force: true })

  // ─── Готовые программы ───
  const dir = resolve(root, env.DALYCINEMA_AGENTS_DIR || join(env.DALYCINEMA_DATA_DIR || 'data', 'agents'))
  const name = 'dalycinema-agent-linux-x86_64'
  if (!existsSync(join(dir, name))) {
    mkdirSync(dir, { recursive: true })
    undo.push(async () => rmSync(join(dir, name), { force: true }))
    writeFileSync(join(dir, name), 'программа')
    const got = await fetch(`${base}/api/agent/files/${name}`)
    need((await list(boris)).programs.some(p => p.file === name && p.os === 'linux' && p.sizeBytes === 18) && await got.text() === 'программа' && (await fetch(`${base}/api/agent/files/..%2F..%2F.env`)).status === 404 && (await fetch(`${base}/api/agent/files/dalycinema-agent-windows-x86_64.exe`)).status === 404, 'сервер раздаёт готовую программу и только её')
  }
  // Общий всё это время работал
  await sleep(50)
  need((await api('GET', '/api/admin/agent')).json.online && b1.open && asked(b1) === 0, 'общий и чужой личный ничего не заметили')
  b1.link.end()
}

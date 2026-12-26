// Плагин-марионетка: настоящий модуль WebAssembly, который пересылает свои вызовы проверке и делает то, что она ответит.
import { execFileSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { root } from './lab.mjs'

export const frame = (json, tail = Buffer.alloc(0)) => {
  const j = Buffer.from(JSON.stringify(json))
  const n = Buffer.alloc(4)
  n.writeUInt32LE(j.length)
  return Buffer.concat([n, j, Buffer.from(tail)])
}
const unframe = (raw) => { const n = raw.readUInt32LE(0); return { json: JSON.parse(raw.subarray(4, 4 + n)), tail: raw.subarray(4 + n) } }
const hex = b => [...b].map(x => `\\${x.toString(16).padStart(2, '0')}`).join('')
/** `about` — описание, `abi` — версия договора. Сеанс — восемь знаков в конце адреса: их марионетка подставляет сама. */
export function puppet(about, port, abi = 1) {
  const head = frame({ op: 'fetch', method: 'POST', url: `http://127.0.0.1:${port}/puppet?00000000`, raw: true })
  const sid = head.indexOf('00000000')
  const told = frame({ ok: about })
  const wat = `(module
    (import "dalycinema" "host" (func $host (param i32 i32) (result i64)))
    (memory (export "memory") 4)
    (global $next (mut i32) (i32.const 131072))
    (data (i32.const 1024) "${hex(told)}") (data (i32.const 65536) "${hex(head)}")
    (func (export "dc_abi") (result i32) (i32.const ${abi}))
    (func $alloc (export "dc_alloc") (param $n i32) (result i32) (local $at i32)
      (local.set $at (global.get $next)) (global.set $next (i32.add (global.get $next) (local.get $n)))
      (if (i32.gt_u (global.get $next) (i32.mul (memory.size) (i32.const 65536)))
        (then (drop (memory.grow (i32.add (i32.const 1) (i32.div_u (local.get $n) (i32.const 65536)))))))
      (local.get $at))
    (func (export "dc_describe") (result i64) (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const ${told.length})))
    (func (export "dc_call") (param $at i32) (param $len i32) (result i64)
      (local $m i32) (local $r i64) (local $p i32) (local $n i32) (local $t i32) (local $op i32)
      (loop $again
        (local.set $m (call $alloc (i32.add (i32.const ${head.length}) (local.get $len))))
        (memory.copy (local.get $m) (i32.const 65536) (i32.const ${head.length}))
        (memory.copy (i32.add (local.get $m) (i32.const ${head.length})) (local.get $at) (local.get $len))
        (local.set $r (call $host (local.get $m) (i32.add (i32.const ${head.length}) (local.get $len))))
        (local.set $p (i32.wrap_i64 (i64.shr_u (local.get $r) (i64.const 32)))) (local.set $n (i32.wrap_i64 (local.get $r)))
        (local.set $t (i32.add (i32.const 4) (i32.load (local.get $p))))
        (if (i32.ge_u (local.get $t) (local.get $n)) (then (return (local.get $r))))
        (local.set $op (i32.load8_u (i32.add (local.get $p) (local.get $t))))
        (local.set $at (i32.add (i32.add (local.get $p) (local.get $t)) (i32.const 9)))
        (local.set $len (i32.sub (i32.sub (local.get $n) (local.get $t)) (i32.const 9)))
        (if (i32.eq (local.get $op) (i32.const 114)) (then (return (i64.or (i64.shl (i64.extend_i32_u (local.get $at)) (i64.const 32)) (i64.extend_i32_u (local.get $len))))))
        (if (i32.eq (local.get $op) (i32.const 108)) (then (loop $x (br $x))))
        (if (i32.eq (local.get $op) (i32.const 109)) (then (loop $x (br_if $x (i32.ne (memory.grow (i32.const 16)) (i32.const -1)))) (unreachable)))
        (if (i32.eq (local.get $op) (i32.const 117)) (then (unreachable)))
        (memory.copy (i32.const ${65536 + sid}) (i32.sub (local.get $at) (i32.const 8)) (i32.const 8))
        (local.set $r (call $host (local.get $at) (local.get $len)))
        (local.set $at (i32.wrap_i64 (i64.shr_u (local.get $r) (i64.const 32)))) (local.set $len (i32.wrap_i64 (local.get $r)))
        (br $again))
      (unreachable)))`
  return execFileSync('cargo', ['run', '-q', '-p', 'dalycinema-plugin', '--example', 'wat'], { cwd: root, input: wat, maxBuffer: 32 << 20 })
}
const sessions = new Map()
export class Stop { constructor(op) { this.op = op } }
/** Один вызов марионетки: `host` — обращение к серверу от её имени. */
function converse(sid, call, act) {
  let send
  const out = new Promise((r) => { send = r })
  const s = { reply: send, answer: null }
  sessions.set(sid, s)
  const host = async (ask, tail) => {
    const back = new Promise((r) => { s.answer = r })
    s.reply(Buffer.concat([Buffer.from(`h${sid}`), frame(ask, tail)]))
    const { json, tail: bytes } = unframe(await back)
    if (json.error) throw Object.assign(new Error(json.error), { code: json.code })
    return { ok: json.ok, bytes }
  }
  const end = (op, body = Buffer.alloc(0)) => { sessions.delete(sid); s.reply(Buffer.concat([Buffer.from(`${op}${sid}`), body])) }
  Promise.resolve().then(() => act(call, host)).then(
    r => Buffer.isBuffer(r) ? end('r', r) : end('r', frame({ ok: r?.json ?? r ?? null }, r?.tail)),
    e => e instanceof Stop ? end(e.op) : end('r', frame({ error: e.message, ...(e.code && { code: e.code }), ...(e.field && { field: e.field }) })),
  )
  return out
}

/** Обработчик адреса `/puppet`. `act(вызов, host)` — что делает марионетка. Обрыв сервером видно по `gone`. */
export const stage = (act, gone = () => {}) => async (q, r, body) => {
  // Дальше сервер мог дописать ключ аккаунта
  const sid = q.url.split('?')[1].slice(0, 8)
  let out
  if (sessions.has(sid)) {
    const s = sessions.get(sid)
    out = new Promise((ok) => { s.reply = ok })
    s.answer(body)
  } else {
    out = converse(randomBytes(4).toString('hex'), unframe(body).json, act)
  }
  r.on('close', () => r.writableFinished || gone(sid))
  r.end(await out)
}

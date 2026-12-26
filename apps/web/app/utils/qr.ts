// QR-код без библиотек: байты, уровень M, версии 1–10 (до 213 байт) — ссылке приглашения хватает

/** Блоки уровня M: [байт коррекции на блок, [блоков, байт данных]…] */
const BLOCKS: [number, ...[number, number][]][] = [[10, [1, 16]], [16, [1, 28]], [26, [1, 44]], [18, [2, 32]], [24, [2, 43]], [16, [4, 27]], [18, [4, 31]], [22, [2, 38], [2, 39]], [22, [3, 36], [2, 37]], [26, [4, 43], [1, 44]]]
const ALIGN = [[], [6, 18], [6, 22], [6, 26], [6, 30], [6, 34], [6, 22, 38], [6, 24, 42], [6, 26, 46], [6, 28, 50]]

function mul(a: number, b: number) {
  let r = 0
  for (let i = 7; i >= 0; i--) { r = (r << 1) ^ ((r >>> 7) * 0x11D); r ^= ((b >>> i) & 1) * a }
  return r
}
/** Байты коррекции Рида — Соломона */
function ecc(data: number[], n: number) {
  const gen: number[] = Array.from({ length: n }, (_, i) => (i === n - 1 ? 1 : 0))
  let root = 1
  for (let i = 0; i < n; i++) {
    for (let j = 0; j < n; j++) { gen[j] = mul(gen[j]!, root); if (j + 1 < n) gen[j]! ^= gen[j + 1]! }
    root = mul(root, 2)
  }
  const rem: number[] = Array.from({ length: n }, () => 0)
  for (const b of data) {
    const f = b ^ rem.shift()!
    rem.push(0)
    gen.forEach((g, i) => { rem[i]! ^= mul(g, f) })
  }
  return rem
}

const MASKS: ((x: number, y: number) => boolean)[] = [
  (x, y) => (x + y) % 2 === 0, (_, y) => y % 2 === 0, x => x % 3 === 0, (x, y) => (x + y) % 3 === 0,
  (x, y) => (Math.floor(x / 3) + Math.floor(y / 2)) % 2 === 0, (x, y) => ((x * y) % 2) + ((x * y) % 3) === 0,
  (x, y) => (((x * y) % 2) + ((x * y) % 3)) % 2 === 0, (x, y) => (((x + y) % 2) + ((x * y) % 3)) % 2 === 0,
]

/** Чем меньше, тем легче прочитать: длинные полосы, квадраты 2×2, ложные метки, перекос тёмного */
function penalty(m: boolean[][]) {
  const n = m.length
  let sum = 0
  let dark = 0
  for (const at of [(i: number, j: number) => m[i]![j]!, (i: number, j: number) => m[j]![i]!]) {
    for (let i = 0; i < n; i++) {
      let run = 0
      let bits = ''
      for (let j = 0; j < n; j++) {
        bits += at(i, j) ? 1 : 0
        run = j && at(i, j) === at(i, j - 1) ? run + 1 : 1
        if (run === 5) sum += 3
        else if (run > 5) sum++
      }
      for (let j = 0; j + 11 <= n; j++) { const s = bits.slice(j, j + 11); if (s === '10111010000' || s === '00001011101') sum += 40 }
    }
  }
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < n; x++) {
      if (m[y]![x]) dark++
      if (x && y && m[y]![x] === m[y - 1]![x] && m[y]![x] === m[y]![x - 1] && m[y]![x] === m[y - 1]![x - 1]) sum += 3
    }
  }
  return sum + Math.floor(Math.abs(dark * 20 - n * n * 10) / (n * n)) * 10
}

/** Точки кода, строка за строкой; null — текст длиннее, чем помещается */
export function qrMatrix(text: string): boolean[][] | null {
  const bytes = [...new TextEncoder().encode(text)]
  const v = BLOCKS.findIndex(([, ...g], i) => g.reduce((s, [n, k]) => s + n * k, 0) * 8 >= 4 + (i < 9 ? 8 : 16) + bytes.length * 8) + 1
  if (!v) return null
  const [ec, ...groups] = BLOCKS[v - 1]!
  const cap = groups.reduce((s, [n, k]) => s + n * k, 0)

  const bits: number[] = []
  const put = (val: number, len: number) => { for (let i = len - 1; i >= 0; i--) bits.push((val >>> i) & 1) }
  put(4, 4)
  put(bytes.length, v < 10 ? 8 : 16)
  bytes.forEach(b => put(b, 8))
  put(0, Math.min(4, cap * 8 - bits.length))
  while (bits.length % 8) bits.push(0)
  const data: number[] = []
  for (let i = 0; i < bits.length; i += 8) data.push(Number.parseInt(bits.slice(i, i + 8).join(''), 2))
  for (let pad = 0xEC; data.length < cap; pad ^= 0xEC ^ 0x11) data.push(pad)

  const parts: number[][] = []
  let from = 0
  for (const [n, k] of groups) for (let i = 0; i < n; i++) { parts.push(data.slice(from, from + k)); from += k }
  const codes = parts.map(p => ecc(p, ec))
  const stream: number[] = []
  for (let i = 0; i < Math.max(...parts.map(p => p.length)); i++) for (const p of parts) if (i < p.length) stream.push(p[i]!)
  for (let i = 0; i < ec; i++) for (const c of codes) stream.push(c[i]!)

  const n = v * 4 + 17
  const m = Array.from({ length: n }, () => Array.from({ length: n }, () => false))
  /** Служебные точки: данные и маска их не касаются */
  const fixed = Array.from({ length: n }, () => Array.from({ length: n }, () => false))
  const dot = (x: number, y: number, on: boolean) => { if (x >= 0 && y >= 0 && x < n && y < n) { m[y]![x] = on; fixed[y]![x] = true } }
  for (let i = 0; i < n; i++) { dot(6, i, i % 2 === 0); dot(i, 6, i % 2 === 0) }
  for (const [cx, cy] of [[3, 3], [n - 4, 3], [3, n - 4]] as const) for (let y = -4; y <= 4; y++) for (let x = -4; x <= 4; x++) { const d = Math.max(Math.abs(x), Math.abs(y)); dot(cx + x, cy + y, d !== 2 && d !== 4) }
  const al = ALIGN[v - 1]!
  al.forEach((cx, i) => al.forEach((cy, j) => {
    if ((!i && !j) || (!i && j === al.length - 1) || (i === al.length - 1 && !j)) return
    for (let y = -2; y <= 2; y++) for (let x = -2; x <= 2; x++) dot(cx + x, cy + y, Math.max(Math.abs(x), Math.abs(y)) !== 1)
  }))
  if (v >= 7) {
    let r = v
    for (let i = 0; i < 12; i++) r = (r << 1) ^ ((r >>> 11) * 0x1F25)
    const w = (v << 12) | r
    for (let i = 0; i < 18; i++) { const on = ((w >>> i) & 1) === 1; const a = n - 11 + (i % 3); const b = Math.floor(i / 3); dot(a, b, on); dot(b, a, on) }
  }
  const format = (mask: number) => {
    // Уровень M — биты 00
    let r = mask
    for (let i = 0; i < 10; i++) r = (r << 1) ^ ((r >>> 9) * 0x537)
    const w = ((mask << 10) | r) ^ 0x5412
    const bit = (i: number) => ((w >>> i) & 1) === 1
    for (let i = 0; i <= 5; i++) dot(8, i, bit(i))
    dot(8, 7, bit(6)); dot(8, 8, bit(7)); dot(7, 8, bit(8))
    for (let i = 9; i < 15; i++) dot(14 - i, 8, bit(i))
    for (let i = 0; i < 8; i++) dot(n - 1 - i, 8, bit(i))
    for (let i = 8; i < 15; i++) dot(8, n - 15 + i, bit(i))
    dot(8, n - 8, true)
  }
  format(0)

  let i = 0
  for (let right = n - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5
    for (let step = 0; step < n; step++) {
      for (const x of [right, right - 1]) {
        const y = ((right + 1) & 2) === 0 ? n - 1 - step : step
        if (!fixed[y]![x] && i < stream.length * 8) { m[y]![x] = ((stream[i >>> 3]! >>> (7 - (i & 7))) & 1) === 1; i++ }
      }
    }
  }
  const flip = (k: number) => { for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) if (!fixed[y]![x] && MASKS[k]!(x, y)) m[y]![x] = !m[y]![x] }
  let best = 0
  let low = Infinity
  for (let k = 0; k < 8; k++) {
    format(k); flip(k)
    const p = penalty(m)
    if (p < low) { low = p; best = k }
    flip(k)
  }
  format(best); flip(best)
  return m
}
/** Тёмные точки одним путём SVG: поля — 4 точки, меньше читалкам мало */
export const qrPath = (m: boolean[][]) => m.flatMap((r, y) => r.map((on, x) => (on ? `M${x + 4} ${y + 4}h1v1h-1z` : ''))).join('')

/** Улучшение картинки: разбор сетей и шейдеры WebGPU. Правила — docs/upscale.md, формат — tools/upscale/pack.py */
export const NETS = ['light', 'fine', 'max'] as const
export type Net = (typeof NETS)[number]
export type UpscaleMode = 'off' | 'auto' | Net
export const UPSCALES: UpscaleMode[] = ['off', 'auto', ...NETS]
/** Имена сетей не переводятся */
export const NET_NAMES: Record<Net, string> = { light: 'Anime4K', fine: 'ArtCNN 16', max: 'ArtCNN 32' }
export const netFile = (n: Net, clean: boolean) => (clean && n !== 'light' ? `${n}-clean` : n)

export interface NetLayer { in: number[], act: 'none' | 'relu' | 'crelu', k: 1 | 3, out: number, add: number | null, at: number }
export interface NetFile { input: 'luma' | 'rgb', layers: NetLayer[], weights: Uint16Array }

export function parseNet(data: ArrayBuffer): NetFile {
  const v = new DataView(data)
  if (data.byteLength < 8 || v.getUint32(0) !== 0x44434E4E) throw new Error('не сеть DCNN')
  const n = v.getUint32(4, true)
  const about = JSON.parse(new TextDecoder().decode(new Uint8Array(data, 8, n))) as Omit<NetFile, 'weights'>
  return { ...about, weights: new Uint16Array(data, 8 + n) }
}

/** float16 → число: видеокарты без half-точности получают обычные */
export function half(h: number): number {
  const e = (h >> 10) & 31
  const f = h & 1023
  const v = e === 0 ? f * 2 ** -24 : e === 31 ? (f ? NaN : Infinity) : (1 + f / 1024) * 2 ** (e - 15)
  return h & 0x8000 ? -v : v
}

/** Сколько четвёрок каналов входит в слой */
export const groupsIn = (net: NetFile, l: NetLayer) => l.in.reduce((s, i) => s + (i < 0 ? 1 : net.layers[i]!.out / 4), 0) * (l.act === 'crelu' ? 2 : 1)
/** Сколько матриц у слоя: выходы × входы × точки ядра */
export const matrices = (net: NetFile, l: NetLayer) => l.out / 4 * groupsIn(net, l) * l.k * l.k

/** Какие слои жить могут в одной памяти: слой → номер места. Место свободно, когда слой прочитали в последний раз */
export function places(net: NetFile): number[] {
  const last = net.layers.map((_, i) => net.layers.reduce((s, l, j) => (l.in.includes(i) || l.add === i ? j : s), i === net.layers.length - 1 ? Infinity : i))
  const held: { until: number, out: number }[] = []
  return net.layers.map((l, i) => {
    let at = held.findIndex(h => h.until < i && h.out === l.out)
    if (at < 0) at = held.push({ until: 0, out: l.out }) - 1
    held[at]!.until = last[i]!
    return at
  })
}

/** Кадр → точки, которые читает сеть: цвет и яркость BT.709 в четвёртом числе */
export const intakeWgsl = (external: boolean) => `
@group(0) @binding(0) var src: ${external ? 'texture_external' : 'texture_2d<f32>'};
@group(0) @binding(1) var dst: texture_storage_2d<rgba16float, write>;
@compute @workgroup_size(8, 8) fn main(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(dst);
  if (any(id.xy >= size)) { return; }
  let c = textureLoad(src, id.xy${external ? '' : ', 0'}).rgb;
  textureStore(dst, id.xy, vec4f(c, dot(c, vec3f(0.2126, 0.7152, 0.0722))));
}`

/** Слой сети. Сперва читаем все точки, потом умножаем, всё развёрнуто: проверено на Apple M4 — раздавать точку выходам по одной
 *  в 1,3 раза медленнее, свёртка Винограда — втрое: не хватает регистров */
export function layerWgsl(net: NetFile, n: number, f16: boolean): string {
  const l = net.layers[n]!
  const V = f16 ? 'vec4<f16>' : 'vec4f'
  const outs = l.out / 4
  const all = groupsIn(net, l)
  const taps = l.k * l.k
  const code: string[] = []
  // Порядок четвёрок тот же, что у весов: слой за слоем, у crelu сперва плюсы, потом минусы
  let base = 0
  l.in.forEach((i, j) => {
    const groups = i < 0 ? 1 : net.layers[i]!.out / 4
    for (let g = 0; g < groups; g++) for (let t = 0; t < taps; t++) {
      const at = l.k === 1 ? 'p' : `clamp(p + vec2i(${t % 3 - 1}, ${Math.floor(t / 3) - 1}), vec2i(0), edge)`
      const x = `${V}(${i >= 0 ? `textureLoad(t${j}, ${at}, ${g}, 0)` : net.input === 'luma' ? `vec4f(textureLoad(t${j}, ${at}, 0).a, 0, 0, 0)` : `textureLoad(t${j}, ${at}, 0)`})`
      const name = `${base + g}_${t}`
      if (l.act === 'crelu') code.push(`let r${name} = ${x}; let x${name} = max(r${name}, ${V}(0)); let x${base + groups + g}_${t} = max(-r${name}, ${V}(0));`)
      else code.push(`let x${name} = ${l.act === 'relu' ? `max(${x}, ${V}(0))` : x};`)
    }
    base += groups * (l.act === 'crelu' ? 2 : 1)
  })
  for (let o = 0; o < outs; o++) {
    code.push(`{ var s = ${V}(b[${o}]);`)
    for (let g = 0; g < all; g++) for (let t = 0; t < taps; t++) code.push(`s += w[${(o * all + g) * taps + t}] * x${g}_${t};`)
    if (l.add != null) code.push(`s += ${V}(textureLoad(plus, p, ${o}, 0));`)
    code.push(`textureStore(dst, p, ${o}, vec4f(s)); }`)
  }
  return `${[f16 ? 'enable f16;' : '',
    `@group(0) @binding(0) var<uniform> w: array<mat4x4<${f16 ? 'f16' : 'f32'}>, ${matrices(net, l)}>;`,
    `@group(0) @binding(1) var<uniform> b: array<vec4f, ${outs}>;`,
    '@group(0) @binding(2) var dst: texture_storage_2d_array<rgba16float, write>;',
    ...l.in.map((i, j) => `@group(0) @binding(${3 + j}) var t${j}: ${i < 0 ? 'texture_2d<f32>' : 'texture_2d_array<f32>'};`),
    l.add == null ? '' : `@group(0) @binding(${3 + l.in.length}) var plus: texture_2d_array<f32>;`].filter(Boolean).join('\n')}
@compute @workgroup_size(8, 8) fn main(@builtin(global_invocation_id) id: vec3u) {
  let p = vec2i(id.xy);
  let edge = vec2i(textureDimensions(t0).xy) - 1;
  if (any(p > edge)) { return; }
  ${code.join('\n  ')}
}`
}

/** Сборка кадра в размер экрана: чёткость — от сети, цвет — из исходного. scale — во сколько раз экран больше кадра, до 2 */
export const composeWgsl = (net: NetFile) => `
@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var fine: texture_2d_array<f32>;
@group(0) @binding(2) var smooth_: sampler;
@group(0) @binding(3) var<uniform> scale: vec4f;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f { return vec4f(f32(i & 1u) * 4 - 1, f32(i >> 1u) * 4 - 1, 0, 1); }
fn point(q: vec2i, edge: vec2i) -> f32 {
  let c = clamp(q, vec2i(0), edge);
  return ${net.input === 'luma' ? 'saturate' : ''}(textureLoad(fine, c / 2, 0, 0)[(c.y % 2) * 2 + c.x % 2]);
}
@fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
  let size = vec2f(textureDimensions(frame));
  let edge = vec2i(size) * 2 - 1;
  let uv = at.xy / (size * scale.xy);
  let base = textureSampleLevel(frame, smooth_, uv, 0);
  let p = uv * size * 2 - 0.5;
  // Меньше чем вдвое: точек сети на точку экрана больше одной — усредняем, иначе рябит
  let r = max(vec2f(1), 2 / scale.xy);
  let lo = vec2i(ceil(p - r + 0.0001));
  let hi = vec2i(floor(p + r - 0.0001));
  var sum = 0.0;
  var all = 0.0;
  for (var y = lo.y; y <= hi.y; y++) { for (var x = lo.x; x <= hi.x; x++) {
    let k = (1 - abs(vec2f(vec2i(x, y)) - p) / r);
    sum += point(vec2i(x, y), edge) * k.x * k.y;
    all += k.x * k.y;
  } }
  let d = sum / all${net.input === 'luma' ? ' - base.a' : ''};
  return vec4f(saturate(base.rgb + d), 1);
}`

/** Размер холста: сколько точек экрана занимает кадр, но не больше чем вдвое против исходного */
export function canvasSize(video: { w: number, h: number }, box: { w: number, h: number }, dpr: number, cover = false) {
  const fit = (cover ? Math.max : Math.min)(box.w * dpr / video.w, box.h * dpr / video.h)
  const scale = Math.min(2, fit)
  return { scale: fit, w: Math.round(video.w * scale), h: Math.round(video.h * scale) }
}

/** Во сколько раз экран больше кадра. Ближе разницы не видно, а видеокарта занята: замеры — docs/upscale.md */
export const WORTH = 1.3
export { isDrawn as canUpscale } from './drawn'

/** Следующая сеть легче; null — легче уже некуда */
export const lighter = (n: Net): Net | null => NETS[NETS.indexOf(n) - 1] ?? null
/** Сеть по замеру средней: `max` считает почти вчетверо дольше, `light` — в пять раз меньше. Занимаем не больше половины кадра.
 *  `top` — что выбрал человек или предел «Авто» */
export function fitNet(fineMs: number, frameMs: number, top: Net): Net {
  const room = frameMs * 0.5
  const fits: Net = fineMs * 3.9 < room ? 'max' : fineMs < room ? 'fine' : 'light'
  return NETS.indexOf(fits) < NETS.indexOf(top) ? fits : top
}

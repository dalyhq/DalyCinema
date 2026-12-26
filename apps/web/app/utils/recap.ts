import type { RecapCard } from '~/api/types'

const [W, H, PAD] = [1080, 1920, 88]
/** Слова по строкам; не влезает в отведённое число строк — конец с многоточием */
export function wrapText(text: string, fits: (s: string) => boolean, most: number): string[] {
  const lines: string[] = []
  // Неразрывный пробел держит число со словом вместе
  for (const word of text.split(/[ \n]+/)) {
    const long = lines.length ? `${lines.at(-1)} ${word}` : word
    if (lines.length && fits(long)) lines[lines.length - 1] = long
    else lines.push(word)
  }
  if (lines.length <= most) return lines
  let end = lines.slice(most - 1).join(' ')
  while (end && !fits(`${end}…`)) end = end.slice(0, -1).trimEnd()
  return [...lines.slice(0, most - 1), `${end}…`]
}
const picture = (src: string) => new Promise<HTMLImageElement | null>((done) => { const i = new Image(); i.crossOrigin = 'anonymous'; i.onload = () => done(i); i.onerror = () => done(null); i.src = src })

/** Итог одной картинкой 1080×1920. Рисуется прямо в браузере: наружу ничего не уходит */
export async function recapPicture(c: RecapCard): Promise<Blob> {
  const [posters] = await Promise.all([Promise.all(c.items.map(x => (x.poster ? picture(imgUrl(x.poster, 480)!) : null))), document.fonts.ready])
  const canvas = Object.assign(document.createElement('canvas'), { width: W, height: H })
  const g = canvas.getContext('2d')!
  const css = getComputedStyle(document.documentElement)
  const [light, dim] = [css.getPropertyValue('--text-1').trim(), css.getPropertyValue('--text-3').trim()]
  const font = (px: number, weight = 400) => { g.font = `${weight} ${px}px ${getComputedStyle(document.body).fontFamily}` }
  const lines = (text: string, y: number, gap: number, most: number, width = W - PAD * 2) => { const all = wrapText(text, s => g.measureText(s).width <= width, most); all.forEach((l, i) => g.fillText(l, PAD, y + i * gap)); return y + (all.length - 1) * gap }
  g.fillStyle = '#000'
  g.fillRect(0, 0, W, H)
  g.fillStyle = dim
  font(36, 500)
  g.fillText(c.top, PAD, 170)
  g.fillStyle = light
  font(132, 650)
  lines(c.value, 300, 132, 1)
  // Первый постер крупно, остальные рядом: порядок года виден сразу
  const shown = posters.filter(p => !!p)
  const draw = (p: HTMLImageElement, x: number, y: number, w: number, h: number) => {
    const k = Math.max(w / p.width, h / p.height)
    g.save()
    g.beginPath()
    g.roundRect(x, y, w, h, 14)
    g.clip()
    g.drawImage(p, x + (w - p.width * k) / 2, y + (h - p.height * k) / 2, p.width * k, p.height * k)
    g.restore()
  }
  const big = shown.length > 1 ? 560 : W - PAD * 2
  const tall = Math.min(big * 1.5, 860)
  if (shown[0]) draw(shown[0], PAD, 390, big, tall)
  // Рядом — ещё два: больше не влезет, не обрезав названий на самих постерах
  const rest = shown.slice(1, 3)
  const w = W - PAD * 2 - big - 24
  const h = Math.min((tall - 24) / 2, w * 1.5)
  rest.forEach((p, i) => draw(p, PAD + big + 24, 390 + i * (h + 24), w, h))
  const start = 390 + (shown.length ? tall : 0) + 100
  c.facts.slice(0, 4).forEach((f, i) => {
    const y = start + i * 118
    g.fillStyle = dim
    font(32)
    g.fillText(f.name, PAD, y)
    g.fillStyle = light
    font(48, 600)
    lines(f.value, y + 54, 54, 1)
  })
  g.fillStyle = dim
  font(34, 600)
  g.fillText('DalyCinema', PAD, H - 76)
  return new Promise((done, fail) => canvas.toBlob(b => (b ? done(b) : fail(new Error('canvas'))), 'image/png'))
}

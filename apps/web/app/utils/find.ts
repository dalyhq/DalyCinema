// Поиск по управлению: слова в любом порядке, ё = е, чужая раскладка
export interface Findable { name: string, /** подпись, раздел, другие слова */ more?: string }

export const fold = (s: string) => s.toLocaleLowerCase().replaceAll('ё', 'е')
const EN = 'qwertyuiop[]asdfghjkl;\'zxcvbnm,.'
const RU = 'йцукенгшщзхъфывапролджэячсмитьбю'
/** «gkfuby» → «плагин», «сщвус» → «codec»: раскладку забывают переключить в обе стороны */
export const swapLayout = (s: string) => [...s.toLowerCase()].map((c) => { const e = EN.indexOf(c), r = RU.indexOf(c); return e >= 0 ? RU[e] : r >= 0 ? EN[r] : c }).join('')

function score(x: Findable, words: string[]) {
  const name = fold(x.name)
  const more = fold(x.more ?? '')
  let sum = 0
  for (const w of words) {
    if (name.startsWith(w)) sum += 4
    else if (name.includes(` ${w}`)) sum += 3
    else if (name.includes(w)) sum += 2
    else if (more.includes(w)) sum += 1
    else return 0
  }
  return sum
}
/** Лучшие сверху, при равенстве — прежний порядок */
export function findIn<T extends Findable>(items: T[], q: string, limit = 8): T[] {
  const run = (s: string) => {
    const words = fold(s).split(/\s+/).filter(Boolean)
    return items.map((x, i) => ({ x, i, s: words.length ? score(x, words) : 0 })).filter(r => r.s).sort((a, b) => b.s - a.s || a.i - b.i).slice(0, limit).map(r => r.x)
  }
  const hits = run(q)
  return hits.length ? hits : run(swapLayout(q))
}

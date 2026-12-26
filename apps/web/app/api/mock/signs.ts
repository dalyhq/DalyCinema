// Нарисованные для мока значки и снимки плагинов: простые формы на ровном цвете, ничьих логотипов
const image = (w: number, h: number, body: string) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}">${body}</svg>`)}`
const sign = (color: string, body: string) => image(64, 64, `<rect width="64" height="64" fill="${color}"/>${body}`)
const F = 'fill="#f3f1ec"'
const L = 'fill="none" stroke="#f3f1ec" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"'

export const SIGN = {
  /** Полка с кассетами */
  archive: sign('#2f6355', `<path ${F} d="M15 14h9v29h-9zM27.500 18h9v25h-9z"/><path ${F} d="m40 19.500 8.500-2.300 6.700 24.800-8.600 2.300z"/><path ${L} d="M12 50h40"/>`),
  /** Две реплики */
  subs: sign('#3f5c93', `<path ${L} d="M14 26h20M42 26h8M14 38h10M32 38h18"/>`),
  /** Карточка из картотеки */
  info: sign('#8a4a36', `<path ${F} d="M16 14h22l10 10v26H16z"/><path fill="none" stroke="#8a4a36" stroke-width="4" stroke-linecap="round" d="M24 30h16M24 39h11"/>`),
  /** Тетрадь с закладкой */
  diary: sign('#6a4d86', `<path ${F} d="M17 13h30v38H17z"/><path fill="#6a4d86" d="M34 13h7v17l-3.500-3.500L34 30z"/>`),
  /** Солнце над горизонтом */
  weekend: sign('#8c6a1f', `<path ${F} d="M18 40a14 14 0 0 1 28 0z"/><path ${L} d="M11 48h42M32 13v5M14 21l3.500 3.500M50 21l-3.500 3.500"/>`),
  /** Раскрытая книга и луна */
  school: sign('#2d5a6e', `<path ${F} d="M12 27c7-2 13-1 20 3 7-4 13-5 20-3v21c-7-2-13-1-20 3-7-4-13-5-20-3z"/><path stroke="#2d5a6e" stroke-width="3" d="M32 31v19"/><circle ${F} cx="32" cy="16" r="5"/>`),
  /** Окно с потоком строк */
  feed: sign('#4c5a3a', `<circle ${F} cx="19" cy="45" r="5"/><path ${L} d="M14 28a22 22 0 0 1 22 22M14 14a36 36 0 0 1 36 36"/>`),
}

const bar = (x: number, y: number, w: number, h = 16, c = '#3a3a3f') => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="4" fill="${c}"/>`
const frame = (body: string) => image(1280, 800, `<rect width="1280" height="800" fill="#0a0a0b"/>${bar(56, 40, 150, 20, '#f3f1ec')}${bar(250, 42, 80)}${bar(350, 42, 90)}${bar(460, 42, 70)}${body}`)
const TINTS = ['#31464f', '#5a3a33', '#3d4a35', '#4a3d5c', '#5c4a2c', '#2f4a45']
const posters = (y: number, n = 6) => Array.from({ length: n }, (_, i) => `<rect x="${56 + i * 200}" y="${y}" width="180" height="270" rx="8" fill="${TINTS[i % 6]}"/>${bar(56 + i * 200, y + 286, 130, 14, '#57575d')}`).join('')
export const SHOT = {
  shelves: frame(`${bar(56, 120, 320, 26, '#f3f1ec')}${posters(170)}${bar(56, 540, 260, 26, '#f3f1ec')}${posters(590)}`),
  list: frame(`${bar(56, 120, 260, 30, '#f3f1ec')}${Array.from({ length: 7 }, (_, i) => `<rect x="56" y="${190 + i * 82}" width="1168" height="1" fill="#26262a"/>${bar(56, 212 + i * 82, 420 - i * 28, 18, '#c9c6bf')}${bar(56, 240 + i * 82, 260)}${bar(1120, 220 + i * 82, 104, 28, '#26262a')}`).join('')}`),
  title: frame(`<rect x="56" y="120" width="360" height="540" rx="12" fill="#5a3a33"/>${bar(470, 130, 460, 40, '#f3f1ec')}${bar(470, 200, 300)}${[0, 1, 2, 3].map(i => bar(470, 260 + i * 34, 700 - i * 60, 16, '#77757c')).join('')}${bar(470, 430, 180, 52, '#f7a43a')}${bar(670, 430, 150, 52, '#26262a')}${[0, 1, 2].map(i => bar(470 + i * 180, 540, 150, 80, '#1c1c1e')).join('')}`),
  chart: frame(`${bar(56, 120, 340, 30, '#f3f1ec')}${[0, 1, 2].map(i => `${bar(56 + i * 260, 190, 90, 44, '#f3f1ec')}${bar(56 + i * 260, 250, 160)}`).join('')}${[180, 40, 110, 300, 240, 310, 90].map((h, i) => bar(56 + i * 166, 700 - h, 120, h, i === 5 ? '#f7a43a' : '#3a3a3f')).join('')}`),
}

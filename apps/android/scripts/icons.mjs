// Значки приложения — те же Phosphor, что на сайте (лицензия MIT): node scripts/icons.mjs
// Из того же списка собираются и значки приложения для Windows (apps/windows/App/Ui/Ic.cs).
// Слева — имя в коде (`Ic.play`), справа — имя в наборе. Новый значок: строка сюда и прогон скрипта.
import { readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const NAMES = {
  play: 'play-fill', playLine: 'play', pause: 'pause-fill', playCircle: 'play-circle', pauseCircle: 'pause-circle',
  back10: 'arrow-counter-clockwise', forward10: 'arrow-clockwise', next: 'skip-forward-fill', skip: 'fast-forward', replay: 'arrow-counter-clockwise',
  right: 'caret-right', left: 'caret-left', down: 'caret-down', up: 'caret-up', back: 'arrow-left', close: 'x', more: 'dots-three', moreVertical: 'dots-three-vertical',
  search: 'magnifying-glass', check: 'check', checkCircle: 'check-circle', checkCircleFill: 'check-circle-fill', checks: 'checks', circle: 'circle', plus: 'plus', minus: 'minus', minusCircle: 'minus-circle',
  xCircle: 'x-circle', trash: 'trash', pencil: 'pencil-simple', share: 'share-network', send: 'paper-plane-tilt', sendUp: 'arrow-circle-up-fill', copy: 'copy', pin: 'push-pin', refresh: 'arrow-clockwise', link: 'link', external: 'arrow-square-out',
  download: 'download-simple', upload: 'upload-simple', cloud: 'cloud-arrow-down', folder: 'folder', file: 'file', film: 'film-strip', films: 'film-reel', tv: 'television-simple', stack: 'stack', addTo: 'stack-plus', grid: 'squares-four', list: 'list-bullets', numbers: 'list-numbers', lines: 'list',
  home: 'house', homeFill: 'house-fill', gridFill: 'squares-four-fill', bookmark: 'bookmark-simple', bookmarkFill: 'bookmark-simple-fill', downloadFill: 'download-simple-fill', searchFill: 'magnifying-glass-bold', filmFill: 'film-strip-fill', tvFill: 'television-simple-fill', sparkle: 'sparkle', sparkleFill: 'sparkle-fill', peopleFill: 'users-fill', handFill: 'hand-fill', gearFill: 'gear-six-fill',
  gear: 'gear-six', sliders: 'sliders-horizontal', captions: 'subtitles', speaker: 'speaker-high', mute: 'speaker-slash', mic: 'microphone', micFill: 'microphone-fill', music: 'music-notes', speed: 'gauge', moon: 'moon', quality: 'high-definition', pip: 'picture-in-picture', fit: 'arrows-out-simple', fill: 'arrows-in-simple', lock: 'lock-simple', unlock: 'lock-simple-open', rotate: 'device-rotate', cast: 'screencast', episodes: 'cards-three',
  person: 'user', personAdd: 'user-plus', personAsk: 'user-circle-dashed', people: 'users', block: 'prohibit', hand: 'hand', report: 'chat-circle-dots', chat: 'chat-circle', chatText: 'chat-text', smile: 'smiley', gif: 'gif', sticker: 'sticker', keyboard: 'keyboard',
  bell: 'bell', bellFill: 'bell-fill', bellOff: 'bell-slash', info: 'info', warning: 'warning', alert: 'warning-circle', offline: 'wifi-slash', noConnection: 'wifi-x', hourglass: 'hourglass-medium', clock: 'clock', history: 'clock-counter-clockwise', calendar: 'calendar-blank', gift: 'gift', snow: 'snowflake',
  star: 'star', starFill: 'star-fill', like: 'thumbs-up', likeFill: 'thumbs-up-fill', dislike: 'thumbs-down', dislikeFill: 'thumbs-down-fill', heart: 'heart', eye: 'eye', eyeOff: 'eye-slash', masks: 'mask-happy', binoculars: 'binoculars',
  plugin: 'puzzle-piece', computer: 'desktop', devices: 'devices', phone: 'device-mobile', globe: 'globe-simple', key: 'key', shield: 'shield-check', exit: 'sign-out', image: 'image', tray: 'tray', sort: 'arrows-down-up', filter: 'funnel-simple', qr: 'qr-code', disk: 'hard-drives', magnet: 'magnet', cookie: 'cookie',
}
const home = join(dirname(fileURLToPath(import.meta.url)), '..')
const set = JSON.parse(readFileSync(join(home, '../web/node_modules/@iconify-json/ph/icons.json'), 'utf8'))
const dir = join(home, 'app/src/main/res/drawable')
for (const f of readdirSync(dir)) if (f.startsWith('ic_')) rmSync(join(dir, f))

/** Разбор Android не понимает слитные флаги дуги («a8 8 0 01-8»): пишем числа по одному */
function spaced(d) {
  const arity = { m: 2, l: 2, h: 1, v: 1, c: 6, s: 4, q: 4, t: 2, a: 7, z: 0 }
  let i = 0, out = ''
  while (i < d.length) {
    const c = d[i]
    if (/[a-z]/i.test(c)) { i++; out += c; if (c.toLowerCase() === 'z') continue; let n = 0; const need = arity[c.toLowerCase()]
      for (;;) {
        while (/[\s,]/.test(d[i] ?? '')) i++
        if (i >= d.length || /[a-df-z]/i.test(d[i])) break
        const flag = need === 7 && (n % 7 === 3 || n % 7 === 4)
        const m = flag ? d[i] : /^[-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/i.exec(d.slice(i))[0]
        out += (n ? ' ' : '') + m; i += m.length; n++
      }
    } else i++
  }
  return out
}
/** После замыкания контура Windows отсчитывает «m» от последней точки, а не от начала контура: начала пишем по-настоящему */
function anchored(d) {
  let [x, y, sx, sy, out] = [0, 0, 0, 0, '']
  const near = v => +v.toFixed(3)
  for (const [, c, rest] of d.matchAll(/([a-z])([^a-z]*)/gi)) {
    const n = rest.trim() ? rest.trim().split(/\s+/).map(Number) : [], C = c.toUpperCase(), own = c === C
    if (C === 'Z') { [x, y] = [sx, sy]; out += c; continue }
    const size = { M: 2, L: 2, H: 1, V: 1, C: 6, S: 4, Q: 4, T: 2, A: 7 }[C]
    let first = null
    for (let i = 0; i < n.length; i += size) {
      const [dx, dy] = C === 'H' ? [n[i], own ? y : 0] : C === 'V' ? [own ? x : 0, n[i]] : [n[i + size - 2], n[i + size - 1]];
      [x, y] = own ? [dx, dy] : [x + dx, y + dy]
      if (C === 'M' && !i) [sx, sy, first] = [x, y, `M${near(x)} ${near(y)}`]
    }
    out += first ? first + (n.length > 2 ? (own ? 'L' : 'l') + n.slice(2).join(' ') : '') : c + rest
  }
  return out
}
const file = n => `ic_${n.replaceAll('-', '_')}`
for (const n of new Set(Object.values(NAMES))) {
  const body = set.icons[n]?.body ?? set.icons[set.aliases?.[n]?.parent]?.body
  if (!body) throw new Error(`нет значка ${n}`)
  const paths = [...body.matchAll(/<path[^>]*? d="([^"]+)"/g)].map(m => `  <path android:fillColor="#FFFFFFFF" android:pathData="${spaced(m[1])}" />`)
  writeFileSync(join(dir, `${file(n)}.xml`), `<vector xmlns:android="http://schemas.android.com/apk/res/android" android:width="24dp" android:height="24dp" android:viewportWidth="256" android:viewportHeight="256">\n${paths.join('\n')}\n</vector>\n`)
}
writeFileSync(join(home, 'app/src/main/kotlin/rest/daly/cinema/ui/Ic.kt'), `package rest.daly.cinema.ui

import rest.daly.cinema.R

/** Значки. Собирает \`scripts/icons.mjs\`, руками не править */
object Ic {
${Object.entries(NAMES).map(([k, v]) => `    val ${k} = R.drawable.${file(v)}`).join('\n')}
}
`)
// Windows: те же рисунки строками
const windows = join(home, '../windows/App/Ui/Ic.cs')
writeFileSync(windows, `namespace DalyCinema.Ui;

/// <summary>Значки: рисунок в поле 256×256. Собирает apps/android/scripts/icons.mjs, руками не править</summary>
static class Ic {
${Object.entries(NAMES).map(([k, v]) => `    public const string @${k} = "${[...(set.icons[v]?.body ?? set.icons[set.aliases[v].parent].body).matchAll(/<path[^>]*? d="([^"]+)"/g)].map(m => anchored(spaced(m[1]))).join(' ')}";`).join('\n')}
}
`)
console.log(`значков: ${Object.keys(NAMES).length}`)

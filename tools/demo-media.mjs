#!/usr/bin/env node
// Демо-медиатека для разработки: вымышленные тайтлы из макетов, настоящие файлы в папке media/.
// Нужны ffmpeg и сеть (картинки Lorem Picsum). Запуск: node tools/demo-media.mjs [папка] [--only=id,id] [--clean]
// У каждой озвучки свой тон: по нему слышно и видно в анализе, какая дорожка играет.
//   440 Гц — оригинал, 660 — первая озвучка, 880 — вторая, 990 — третья.
import { execFile } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { cpus } from 'node:os'
import { dirname, extname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { promisify } from 'node:util'

const run = promisify(execFile)
const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const flags = process.argv.slice(2).filter(a => a.startsWith('--'))
const out = resolve(process.argv.slice(2).find(a => !a.startsWith('--')) ?? join(root, 'media'))
// --only=saito,canyon — пересобрать только эти тайтлы; --clean — удалить промежуточные файлы
const only = flags.find(f => f.startsWith('--only='))?.slice(7).split(',')
const cache = join(out, '.cache')
mkdirSync(cache, { recursive: true })
globalThis.window = globalThis
;(0, eval)(readFileSync(join(root, 'design/fixtures/data.js'), 'utf8'))
const { titles, saito } = globalThis.DC

/** Файл появляется в библиотеке целиком: сервер следит за папкой и иначе увидел бы обрывок. */
let part = 0
async function ff(...args) {
  const list = args.flat().map(String)
  const target = list.pop()
  const tmp = join(cache, `part-${process.pid}-${part++}${extname(target)}`)
  await run('ffmpeg', ['-v', 'error', '-nostdin', '-y', ...list, tmp], { maxBuffer: 1 << 26 })
  renameSync(tmp, target)
}
const xml = s => String(s ?? '').replace(/&/g, '&amp;').replace(/</g, '&lt;')
const dir = (...p) => { const d = join(...p); mkdirSync(d, { recursive: true }); return d }

async function picture(id, w, h) {
  const file = join(cache, `${id}-${w}x${h}.jpg`)
  if (!existsSync(file)) {
    const res = await fetch(`https://picsum.photos/id/${id}/${w}/${h}`)
    if (!res.ok) throw new Error(`picsum ${id}: ${res.status}`)
    writeFileSync(file, Buffer.from(await res.arrayBuffer()))
  }
  return file
}

/** Немое видео: слайды по 8 секунд с медленным движением. Одно на тайтл, серии делят его. */
async function reel(id, images, seconds, { w = 1280, h = 720, codec = ['-c:v', 'libx264', '-preset', 'ultrafast', '-crf', 27, '-pix_fmt', 'yuv420p'], name = 'h264' } = {}) {
  const file = join(cache, `${id}-${name}-${w}x${h}-${seconds}.mkv`)
  if (existsSync(file)) return file
  const pics = await Promise.all(images.map(i => picture(i, 1920, 1080)))
  const each = 8
  const inputs = pics.flatMap(p => ['-loop', 1, '-framerate', 24, '-t', each, '-i', p])
  const zoom = pics.map((_, i) => `[${i}:v]scale=${Math.round(w * 1.12 / 2) * 2}:-2,crop=${w}:${h}:'(iw-ow)*t/${each}':'(ih-oh)/2',setsar=1[v${i}]`)
  const one = join(cache, `${id}-${name}-${w}x${h}-loop.mkv`)
  await ff(inputs, '-filter_complex', `${zoom.join(';')};${pics.map((_, i) => `[v${i}]`).join('')}concat=n=${pics.length}${name === 'hdr' ? ',setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc' : ''}[v]`, '-map', '[v]', codec, '-g', 72, one)
  await ff('-stream_loop', -1, '-i', one, '-t', seconds, '-c', 'copy', file)
  return file
}

/** Звук: тихий тон дорожки, своя для каждой серии мелодия и общая для сезона — в опенинге и эндинге.
 *  Тон прерывается по-своему в каждой серии: сплошной был бы «одинаковым звуком» на всю длину. */
const tune = (seed, step = 0.3, t = 't') => {
  const note = k => `(180*pow(2\\,floor(mod(abs(sin((floor(${t}/${step})+${seed * 1117 + 1})*${k}))*43758.5453\\,1)*30)/12))`
  return `0.4*sin(2*PI*${note(12.9898)}*${t})+0.3*sin(2*PI*${note(78.233)}*${t})`
}
async function sound(file, { hz, seconds, seed, show = seed, opening, ending, codec, channels = 2 }) {
  // Всё одним выражением: adelay в ffmpeg 9 подмешивает задержанный звук ещё и в начало
  let music = tune(seed)
  for (const [m, key] of [[opening, 1], [ending, 2]]) {
    if (m) music = `if(between(t\\,${m[0]}\\,${m[1]})\\,${tune(show * 100 + key, 0.35, `(t-${m[0]})`)}\\,${music})`
  }
  const voice = `0.12*sin(2*PI*${hz}*t)*gt(sin(t*${1 + (seed % 5) / 7}+${seed % 11})\\,0)`
  await ff('-filter_complex', `aevalsrc='${music}+${voice}':s=16000:d=${seconds},aresample=48000[a]`, '-map', '[a]', '-ac', channels, codec, file)
  return file
}
const AAC = ['-c:a', 'aac', '-b:a', '128k']
const AC3 = ['-c:a', 'ac3', '-b:a', '384k']
const FLAC = ['-c:a', 'flac']
const DTS = ['-c:a', 'dca', '-strict', -2, '-b:a', '768k']

const clock = (t, sep) => `${String(Math.floor(t / 3600)).padStart(2, '0')}:${String(Math.floor(t / 60) % 60).padStart(2, '0')}:${String(Math.floor(t) % 60).padStart(2, '0')}${sep}000`
const LINES = {
  ru: ['Ты это слышишь?', 'Сигнал повторяется каждую ночь.', 'Не выключай свет.', 'Мы здесь не одни.', 'Поезд пришёл раньше расписания.', 'Она ждала письма целый год.'],
  en: ['Do you hear that?', 'The signal repeats every night.', 'Leave the light on.', 'We are not alone here.', 'The train came ahead of schedule.', 'She waited a whole year for the letter.'],
}
const srt = (lang, seconds, step = 6) => Array.from({ length: Math.floor(seconds / step) }, (_, i) => `${i + 1}\n${clock(i * step + 1, ',')} --> ${clock(i * step + 5, ',')}\n${LINES[lang][i % 6]}\n`).join('\n')
const ass = (lines) => `[Script Info]
ScriptType: v4.00+
PlayResX: 1280
PlayResY: 720

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Arial,48,&H00FFFFFF,&H000000FF,&H00141414,&H80000000,-1,0,0,0,100,100,0,0,1,3,1,2,60,60,42,1
Style: Sign,Arial,40,&H0053B8FF,&H000000FF,&H00101010,&H00000000,-1,0,0,0,100,100,2,0,1,2,0,8,30,30,40,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
${lines.join('\n')}
`
const at = t => `${Math.floor(t / 3600)}:${String(Math.floor(t / 60) % 60).padStart(2, '0')}:${String(t % 60).padStart(2, '0')}.00`
const signs = s => Array.from({ length: Math.floor(s / 30) }, (_, i) => `Dialogue: 1,${at(i * 30 + 2)},${at(i * 30 + 9)},Sign,,0,0,0,,{\\fad(300,300)\\pos(980,150)\\frz-6}Станция Сайто`)
const talk = s => Array.from({ length: Math.floor(s / 6) }, (_, i) => `Dialogue: 0,${at(i * 6 + 1)},${at(i * 6 + 5)},Default,,0,0,0,,${i % 4 === 3 ? '{\\i1}' : ''}${LINES.ru[i % 6]}`)

const PEOPLE = ['Сигрид Хольм', 'Андерс Вик', 'Мария Лунд', 'Томас Рейн', 'Ева Клее', 'Юн Дал', 'Клара Нест', 'Оскар Фьель']
function nfo(t, tag, extra = '') {
  const n = titles.indexOf(t)
  const cast = t.id === 'saito'
    ? saito.cast.map(c => [c.actor, c.character])
    : [0, 1, 2].map(i => [PEOPLE[(n * 3 + i) % PEOPLE.length], ['Анна', 'Марк', 'Инспектор'][i]])
  const director = t.id === 'saito' ? 'Харуто Иноуэ' : PEOPLE[(n * 5 + 1) % PEOPLE.length]
  return `<?xml version="1.0" encoding="UTF-8"?>
<${tag}>
  <title>${xml(t.title)}</title>
  <originaltitle>${xml(t.original)}</originaltitle>
  <year>${t.year}</year>
  <plot>${xml(t.overview)}</plot>
  <rating>${t.rating ?? 7}</rating>
  <mpaa>${xml(t.age)}</mpaa>
  <country>${xml(t.country ?? 'Япония')}</country>
  <studio>${xml(t.studio ?? 'Demo Pictures')}</studio>
${(t.genres ?? []).map(g => `  <genre>${xml(g)}</genre>`).join('\n')}
  <director>${director}</director>
${cast.map(([a, r]) => `  <actor><name>${xml(a)}</name><role>${xml(r)}</role></actor>`).join('\n')}
${extra}</${tag}>
`
}
async function art(folder, t) {
  await run('cp', [await picture(t.img, 800, 1200), join(folder, 'poster.jpg')])
  await run('cp', [await picture(t.img, 1920, 1080), join(folder, 'fanart.jpg')])
}
const shots = t => [t.img, ...titles.filter(x => x !== t).slice(titles.indexOf(t) % 9, titles.indexOf(t) % 9 + 5).map(x => x.img)]

// ─── Фильмы: каждый проверяет свой случай ───
const MOVIE = 180
const cases = {
  'red-lipstick': 'mp4', 'deep-signal': 'dts', 'last-car': 'hi10', 'ash-desert': 'hdr', 'bench-bay': 'hevc', 'fog-river': 'two', 'height': 'mp4', 'alley': 'cp1251',
}
async function movie(t) {
  const kind = cases[t.id] ?? 'mp4'
  const folder = dir(out, 'Фильмы', `${t.title.replace(/[:/]/g, ' ')} (${t.year})`)
  const name = `${t.original.replace(/[:/ ]+/g, '.')}.${t.year}`
  writeFileSync(join(folder, 'movie.nfo'), nfo(t, 'movie'))
  await art(folder, t)
  const n = titles.indexOf(t)
  const a = (hz, codec, ext, channels) => sound(join(cache, `${t.id}-${hz}.${ext}`), { hz, seconds: MOVIE, seed: n * 10 + hz, codec, channels })
  // Кодировщик DTS в ffmpeg 9 падает прямо за графом фильтров, поэтому через промежуточный файл
  const dts = async hz => { const f = join(cache, `${t.id}-${hz}.dts`); await ff('-i', await a(hz, FLAC, 'flac'), '-ac', 6, DTS, f); return f }
  const lang = (i, l, title) => [`-metadata:s:a:${i}`, `language=${l}`, `-metadata:s:a:${i}`, `title=${title}`]
  if (kind === 'mp4') {
    await ff('-i', await reel(t.id, shots(t), MOVIE), '-i', await a(660, AAC, 'm4a'), '-map', 0, '-map', 1, '-c', 'copy', lang(0, 'rus', 'Дубляж'), '-movflags', '+faststart', join(folder, `${name}.720p.WEB-DL.mp4`))
  } else if (kind === 'dts') {
    writeFileSync(join(cache, 'dts.srt'), srt('ru', MOVIE)); writeFileSync(join(cache, 'dts-en.srt'), srt('en', MOVIE))
    await ff('-i', await reel(t.id, shots(t), MOVIE, { w: 1920, h: 1080 }), '-i', await dts(660), '-i', await a(440, AC3, 'ac3', 6), '-i', join(cache, 'dts.srt'), '-i', join(cache, 'dts-en.srt'),
      '-map', 0, '-map', 1, '-map', 2, '-map', 3, '-map', 4, '-c', 'copy', lang(0, 'rus', 'Дубляж'), lang(1, 'eng', 'Original'), '-metadata:s:s:0', 'language=rus', '-metadata:s:s:1', 'language=eng', join(folder, `${name}.1080p.BluRay.DTS.mkv`))
  } else if (kind === 'hi10') {
    await ff('-i', await reel(t.id, shots(t), MOVIE, { name: 'hi10', codec: ['-c:v', 'libx264', '-preset', 'ultrafast', '-crf', 27, '-pix_fmt', 'yuv420p10le'] }), '-i', await a(440, FLAC, 'flac'), '-map', 0, '-map', 1, '-c', 'copy', lang(0, 'eng', ''), join(folder, `${name}.720p.Hi10P.mkv`))
  } else if (kind === 'hdr') {
    const params = 'hdr10=1:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1):max-cll=1000,400:log-level=error'
    const uhd = await reel(t.id, shots(t).slice(0, 3), MOVIE, { w: 3840, h: 1600, name: 'hdr', codec: ['-c:v', 'libx265', '-preset', 'ultrafast', '-crf', 30, '-pix_fmt', 'yuv420p10le', '-x265-params', params, '-color_primaries', 'bt2020', '-color_trc', 'smpte2084', '-colorspace', 'bt2020nc'] })
    const sdr = await reel(t.id, shots(t), MOVIE, { w: 1920, h: 800 })
    const [ru, en] = [await a(660, AC3, 'ac3', 6), await a(440, AAC, 'm4a')]
    for (const [v, tag] of [[uhd, '2160p.UHD.BluRay.HDR.x265'], [sdr, '1080p.BluRay.x264']])
      await ff('-i', v, '-i', ru, '-i', en, '-map', 0, '-map', 1, '-map', 2, '-c', 'copy', lang(0, 'rus', 'Дубляж'), lang(1, 'eng', 'Original'), join(folder, `${name}.${tag}.mkv`))
  } else if (kind === 'hevc') {
    await ff('-i', await reel(t.id, shots(t), MOVIE, { name: 'hevc', codec: ['-c:v', 'libx265', '-preset', 'ultrafast', '-crf', 30, '-pix_fmt', 'yuv420p', '-x265-params', 'log-level=error'] }), '-i', await a(660, AC3, 'ac3'), '-map', 0, '-map', 1, '-c', 'copy', lang(0, 'rus', 'MVO'), join(folder, `${name}.720p.HEVC.mkv`))
  } else if (kind === 'two') {
    await ff('-i', await reel(t.id, shots(t), MOVIE), '-i', await a(660, AAC, 'm4a'), '-i', await a(880, AC3, 'ac3'), '-i', await a(440, AAC, 'm4a'), '-map', 0, '-map', 1, '-map', 2, '-map', 3, '-c', 'copy',
      lang(0, 'rus', 'Дубляж'), lang(1, 'rus', 'AVO (Гоблин)'), lang(2, 'eng', 'Original'), join(folder, `${name}.720p.BDRip.mkv`))
  } else {
    // Старый рип: субтитры отдельным файлом в Windows-1251
    await ff('-i', await reel(t.id, shots(t), MOVIE), '-i', await a(440, AAC, 'm4a'), '-map', 0, '-map', 1, '-c', 'copy', lang(0, 'eng', ''), join(folder, `${name}.DVDRip.mkv`))
    const map = c => { const u = c.charCodeAt(0); return u < 128 ? u : u >= 0x410 && u <= 0x44f ? u - 0x410 + 0xc0 : c === 'ё' ? 0xb8 : c === 'Ё' ? 0xa8 : 0x3f }
    writeFileSync(join(folder, `${name}.DVDRip.ru.srt`), Buffer.from([...srt('ru', MOVIE)].map(map)))
  }
}

// ─── Сериалы ───
async function series(t) {
  const len = 240
  const folder = dir(out, 'Сериалы', `${t.title.replace(/[:/]/g, ' ')} (${t.year})`)
  writeFileSync(join(folder, 'tvshow.nfo'), nfo(t, 'tvshow'))
  await art(folder, t)
  const video = await reel(t.id, shots(t), len)
  const n = titles.indexOf(t)
  for (let s = 1; s <= Math.min(t.seasons, 2); s++) {
    const season = dir(folder, `Сезон ${s}`)
    for (let e = 1; e <= (s === 1 ? 4 : 2); e++) {
      const seed = n * 1000 + s * 100 + e
      const o = 12 + e * 9
      const make = (hz, ext, codec) => sound(join(cache, `${t.id}-${s}${e}-${hz}.${ext}`), { hz, seconds: len, seed, show: n, opening: [o, o + 45], ending: [len - 42, len - 4], codec })
      const base = join(season, `${t.original.replace(/[:/ ]+/g, '.')}.S0${s}E0${e}.720p.WEB-DL`)
      await ff('-i', video, '-i', await make(660, 'm4a', AAC), '-i', await make(440, 'm4a', AAC), '-map', 0, '-map', 1, '-map', 2, '-c', 'copy',
        '-metadata:s:a:0', 'language=rus', '-metadata:s:a:0', 'title=LostFilm', '-metadata:s:a:1', 'language=eng', '-metadata:s:a:1', 'title=Original', `${base}.mkv`)
      writeFileSync(`${base}.nfo`, `<episodedetails><title>${['Первый снег', 'Чужая частота', 'Обратный отсчёт', 'Свет в окне', 'Возвращение', 'Тихая вода'][(n + s * 2 + e) % 6]}</title><season>${s}</season><episode>${e}</episode><plot>Демонстрационная серия: ${xml(t.title)}, сезон ${s}, серия ${e}.</plot></episodedetails>`)
      writeFileSync(`${base}.ru.srt`, srt('ru', len))
    }
  }
}

// ─── Аниме: так, как лежат настоящие релизы ───
async function anime(t) {
  if (t.kind === 'anime' && !t.episodes) {
    const folder = dir(out, 'Аниме', `${t.original} (${t.year})`)
    writeFileSync(join(folder, 'movie.nfo'), nfo(t, 'movie'))
    await art(folder, t)
    const a = await sound(join(cache, `${t.id}.flac`), { hz: 440, seconds: MOVIE, seed: 77, codec: FLAC })
    await ff('-i', await reel(t.id, shots(t), MOVIE), '-i', a, '-map', 0, '-map', 1, '-c', 'copy', '-metadata:s:a:0', 'language=jpn', join(folder, `[Kawa-Subs] ${t.original} (BD 720p).mkv`))
    return
  }
  const len = 300
  const n = titles.indexOf(t)
  const folder = dir(out, 'Аниме', t.original)
  writeFileSync(join(folder, 'tvshow.nfo'), nfo(t, 'tvshow'))
  await art(folder, t)
  const video = await reel(t.id, shots(t), len)
  const font = ['/System/Library/Fonts/Supplemental/Arial.ttf', '/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf'].find(existsSync)
  for (let e = 1; e <= (t.id === 'saito' ? 6 : 3); e++) {
    const num = String(e).padStart(2, '0')
    const seed = n * 1000 + e
    const o = 10 + (e % 3) * 25
    const make = (hz, ext, codec, extra = {}) => sound(join(cache, `${t.id}-${e}-${hz}.${ext}`), { hz, seconds: len, seed, show: n, opening: [o, o + 60], ending: [len - 70, len - 12], codec, ...extra })
    const file = join(folder, `[Kawa-Subs] ${t.original} - ${num} [720p].mkv`)
    writeFileSync(join(cache, 'full.ass'), ass([...signs(len), ...talk(len)]))
    writeFileSync(join(cache, 'signs.ass'), ass(signs(len)))
    const chapters = join(cache, 'chapters.txt')
    writeFileSync(chapters, `;FFMETADATA1\n${[['Part A', 0, 120], ['Part B', 120, len]].map(([c, a, b]) => `[CHAPTER]\nTIMEBASE=1/1\nSTART=${a}\nEND=${b}\ntitle=${c}\n`).join('')}`)
    await ff('-i', video, '-i', await make(440, 'flac', FLAC), '-i', join(cache, 'full.ass'), '-i', join(cache, 'signs.ass'), '-i', chapters, '-map', 0, '-map', 1, '-map', 2, '-map', 3, '-map_chapters', 4, '-c', 'copy',
      '-metadata:s:a:0', 'language=jpn', '-metadata:s:s:0', 'language=rus', '-metadata:s:s:0', 'title=Полные', '-metadata:s:s:1', 'language=rus', '-metadata:s:s:1', 'title=Надписи и песни',
      font ? ['-attach', font, '-metadata:s:t:0', 'mimetype=application/x-truetype-font', '-metadata:s:t:0', 'filename=Arial.ttf'] : [], file)
    if (t.id === 'saito') {
      const rus = dir(folder, 'Rus Sound', '[Jaskier]')
      await run('cp', [await make(660, 'mka', AC3), join(rus, `[Kawa-Subs] ${t.original} - ${num} [720p].mka`)])
      // Вторая озвучка снята с другого издания: начинается на полсекунды раньше
      const late = dir(folder, 'Rus Sound', '[StudioBand]')
      await run('cp', [await make(880, 'mka', AAC, { opening: [o - 0.5, o + 59.5], ending: [len - 70.5, len - 12.5] }), join(late, `[Kawa-Subs] ${t.original} - ${num} [720p].mka`)])
    }
  }
}

const jobs = titles.filter(t => !only || only.includes(t.id)).map(t => ({ t, go: t.kind === 'film' ? movie : t.kind === 'series' ? series : anime }))
const queue = [...jobs]
await Promise.all(Array.from({ length: Math.max(2, Math.floor(cpus().length / 3)) }, async () => {
  for (let j; (j = queue.shift());) {
    const started = Date.now()
    await j.go(j.t)
    console.log(`${j.t.title}: ${((Date.now() - started) / 1000).toFixed(0)} с`)
  }
}))
// Непонятный файл: сервер должен спросить, а не угадывать
const odd = dir(out, 'Сериалы', 'Разное')
await run('cp', [await sound(join(cache, 'odd.m4a'), { hz: 440, seconds: 20, seed: 1, codec: AAC }), join(odd, 'VID_20190412.m4a')])
await ff('-f', 'lavfi', '-i', 'testsrc2=s=640x360:r=24:d=20', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', join(odd, 'VID_20190412_183000.mp4'))
if (flags.includes('--clean')) rmSync(cache, { recursive: true })
console.log(`Готово: ${out}`)

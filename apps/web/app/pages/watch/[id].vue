<script setup lang="ts">
import type { DeviceCommand, PlaylistItem, Room, SubtitleStyle } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
definePageMeta({ layout: 'bare' })
const route = useRoute()
const router = useRouter()
const { t } = useI18n()
const ui = useUi()
const fmt = useFmt()
const auth = useAuth()
const queue = useQueue()
const live = useLive()
const prefs = computed(() => auth.prefs.player)
/** Тайтл меняется на месте: очередь идёт из фильма в серию, не выходя из полного экрана */
const titleId = ref(route.params.id as string)

const root = useTemplateRef<HTMLElement>('root')
const video = useTemplateRef<HTMLVideoElement>('video')
const p = usePlayer(video)
const s = p.session
const sleep = useSleep(p, video)
const note = useTorrentNote(p, () => titleId.value, () => wanted.episodeId)
const skips = useSkips(p, () => !!upcoming.value)
const upright = useMediaQuery('(max-width: 699px) and (orientation: portrait)')
const lying = useMediaQuery('(max-height: 500px) and (orientation: landscape)')
/** Safari на iPhone разворачивает только системный плеер, а в нём нет пропуска, серий и дорожек.
 *  Поэтому наш занимает всё окно и сам ложится набок */
const turned = ref(false)
watch(upright, () => { turned.value = false })
const stacked = computed(() => upright.value && !turned.value)
const short = computed(() => lying.value || turned.value)

const ep = computed(() => s.value?.episode ?? null)
const epTitle = computed(() => (ep.value ? `${fmt.seasonEp(ep.value.season, ep.value.number)}${ep.value.title ? ` · ${ep.value.title}` : ''}` : ''))
const heading = computed(() => s.value?.extra?.title ?? s.value?.title.title ?? '')
const overview = computed(() => (s.value?.extra ? null : ep.value?.overview ?? s.value?.title.overview))
useHead({ title: () => (s.value ? [heading.value, ep.value && episodeCode(ep.value.season, ep.value.number)].filter(Boolean).join(' · ') : '') })

// ─── Смотреть вместе ───
const together = useTogether(p, video, { gone: dropRoom })
const { create } = useRooms()
const room = together.room
const stickers = useStickers(together)
const aiming = computed(() => !!room.value && stickers.open.value)
/** Пришли по ссылке и ещё ничего не нажали: звук браузер не включит, поэтому сначала спрашиваем */
const gate = shallowRef<Room | null>(null)
/** Приложение есть только для Apple; адреса сервера ссылка не несёт, комнату оно ищет на своём */
const apple = /iPhone|iPad|Macintosh/.test(navigator.userAgent)
// ─── Что играет: тайтл, серия, бонус — и что будет дальше ───
interface Wanted { titleId: string, episodeId?: string, extraId?: string, versionId?: string, releaseId?: string }
const asked = (): Wanted => ({ titleId: route.params.id as string, episodeId: route.query.e as string | undefined, extraId: route.query.x as string | undefined, versionId: route.query.v as string | undefined, releaseId: route.query.r as string | undefined })
/** То, что просили открыть последним */
let wanted = asked()
const inQueue = computed(() => route.query.q === '1' && !room.value && !!queue.current)
/** «С начала» и ссылка на место: ?t=секунды */
const fromTime = () => (route.query.t != null && Number.isFinite(Number(route.query.t)) ? Number(route.query.t) * 1000 : undefined)
const place = (w: Wanted, extra: Record<string, string> = {}) => router.replace({ path: `/watch/${w.titleId}`, query: { ...(w.episodeId && { e: w.episodeId }), ...(w.extraId && { x: w.extraId }), ...extra } })
function start(w: Wanted, o: { at?: number, keep?: boolean } = {}) {
  wanted = w
  titleId.value = w.titleId
  creditsKept.value = false
  p.open({ ...w, at: o.at, quality: o.keep ? s.value?.quality : undefined })
}
const alone = () => start(asked(), { at: fromTime() })
// Адрес сменили снаружи: пульт, ссылка из уведомления
watch(() => [route.params.id, route.query.e, route.query.x], () => {
  if (!route.path.startsWith('/watch/') || room.value || entering) return
  const a = asked()
  if (a.titleId !== wanted.titleId || a.episodeId !== wanted.episodeId || a.extraId !== wanted.extraId) start(a, { at: fromTime() })
})
const { hidden, name: epName } = useSpoilers()
/** Соседнее: в очереди — из неё, иначе серия */
const near = (by: 1 | -1) => {
  if (inQueue.value) { const i = by > 0 ? queue.next : queue.prev; const secret = !!i?.episodeId && hidden({ ...i, id: i.episodeId }); return i && { secret: secret ? i.episodeId : null, still: i.still, title: i.name, eyebrow: (secret ? bareNote(i.note) : i.note) ?? '', go: () => playItem(i) } }
  const e = by > 0 ? s.value?.next : s.value?.prev
  const secret = hidden(e)
  return e ? { secret: secret ? e.id : null, still: e.still, title: secret ? epName(e) : `${e.number}. ${epName(e)}`, eyebrow: fmt.seasonEp(e.season, e.number), go: () => goTo(e) } : null
}
const upcoming = computed(() => near(1))
const previous = computed(() => near(-1))
function dropRoom() { place(wanted) }
function leaveRoom() { together.leave(); if (sheet.value === 'together') sheet.value = null; tab.value = 'tracks'; dropRoom() }
/** Пока входим, серию выбирает enter() */
let entering = false
async function enter(id: string) {
  gate.value = null
  entering = true
  // Safari разрешает звук тому видео, которое тронули прямо в нажатии
  video.value?.load()
  const mine = await together.join(id)
  entering = false
  const r = room.value
  if (r && r.title.id !== titleId.value) { navigateTo(roomLink(r), { replace: true }); return }
  if (r?.episode) wanted = { titleId: titleId.value, episodeId: r.episode.id }
  start(wanted, { at: r && !mine ? together.position() : undefined })
  if (mine) invite()
}
const invite = () => { if (stacked.value) tab.value = 'together'; else sheet.value = 'together' }
async function startRoom() {
  const r = await create(titleId.value, ep.value?.id)
  if (!r) return
  wanted = { titleId: titleId.value, episodeId: ep.value?.id }
  place(wanted, { room: r.id })
  invite()
  await together.join(r.id)
}
/** Лоток лежит внизу кадра, а на стоячем телефоне — под ним, над чатом комнаты */
function throwing() {
  const on = !stickers.open.value
  if (on && stacked.value) invite()
  stickers.open.value = on
}
// Серию сменил кто-то в комнате, возможно и мы сами
watch(() => room.value?.episode?.id, (e) => {
  if (!e || entering || e === wanted.episodeId) return
  if (sheet.value === 'episodes') sheet.value = null
  start({ titleId: titleId.value, episodeId: e }, { at: together.position(), keep: true })
  place(wanted, { room: room.value!.id })
})
const chatOver = computed(() => auth.prefs.together.chatOver)
const roomNote = computed(() => (together.waits.value.length ? t('room.waits', { names: together.waits.value.join(', ') }) : room.value && !together.linked.value ? t('room.lost') : ''))

onMounted(async () => {
  const id = route.query.room as string | undefined
  if (!id) return alone()
  if (navigator.userActivation?.hasBeenActive) return enter(id)
  try { gate.value = await api.get<Room>(`/rooms/${id}`) }
  catch (e) { ui.toast(e instanceof ApiFailure && e.status === 404 ? t('room.closed') : fmt.error(e)); dropRoom(); alone() }
})

// ─── Панели ───
type Sheet = 'tracks' | 'episodes' | 'queue' | 'chapters' | 'more' | 'remote' | 'together'
const sheet = ref<Sheet | null>(null)
const tab = ref<Sheet>('tracks')
const openSheet = (x: Sheet) => { sheet.value = sheet.value === x ? null : x }
watch(stacked, () => { sheet.value = null })
// Ушли с вкладки комнаты — лотка больше не видно, и стикер в руке не держим. Сразу: следом лоток могут открыть снова
watch(tab, () => { stickers.open.value = false }, { flush: 'sync' })

// ─── Управление прячется через 3 секунды ───
const idle = ref(false)
const holding = ref(false)
let timer: ReturnType<typeof setTimeout> | undefined
function wake() {
  idle.value = false
  clearTimeout(timer)
  timer = setTimeout(() => { if (!p.paused.value && !sheet.value && !holding.value && !ui.menu) idle.value = true }, 3000)
}
// Касание кадра само решает, показать управление или спрятать: см. hit()
const stir = (e: PointerEvent) => { if (e.pointerType !== 'touch' || !(e.target as Element).closest('.frame__hit')) wake() }
watch([p.paused, sheet, holding], wake)
onBeforeUnmount(() => clearTimeout(timer))

// ─── Следующая серия ───
const creditsKept = ref(false)
const autoplayed = ref(0)
const asking = ref(false)
const showNext = computed(() => skips.due.value && skips.hasNext.value && !repeating.value && !creditsKept.value && !p.opening.value && !p.error.value)
watch(skips.due, (d) => { if (!d) creditsKept.value = false })
/** Повторяем это же: следующее не зовём */
const repeating = computed(() => queue.repeat === 'one' && !room.value)
const counting = computed(() => showNext.value && sleep.mode.value !== 'end' && !!auth.me?.settings.autoplayNext && !asking.value && !sheet.value && (!p.paused.value || p.ended.value))
function goTo(e: { id: string }) {
  creditsKept.value = false
  sheet.value = null
  if (room.value) { if (room.value.episode?.id !== e.id) together.episode(e.id); return }
  const inList = inQueue.value ? queue.items.find(i => i.episodeId === e.id) : null
  if (inList) { playItem(inList); return }
  start({ titleId: titleId.value, episodeId: e.id }, { keep: true })
  place(wanted)
}
function playItem(i: PlaylistItem) {
  sheet.value = null
  queue.key = i.key
  start({ titleId: i.titleId, episodeId: i.episodeId ?? undefined }, { keep: true, ...(i.watched && { at: 0 }) })
  place(wanted, { q: '1' })
}
function next(auto = false) {
  const e = upcoming.value
  if (!e) return
  // Несколько подряд без единого нажатия — спрашиваем, смотрит ли ещё кто-нибудь
  const most = prefs.value.stillWatching
  if (auto && ++autoplayed.value >= (most ?? Infinity)) { asking.value = true; p.pause(); return }
  if (!auto) autoplayed.value = 0
  e.go()
}
function still() { asking.value = false; autoplayed.value = 0; next() }
const back = () => { if (turned.value) turned.value = false; else exit() }
const exit = () => (window.history.state?.back ? router.back() : router.replace(`/title/${titleId.value}`))
// Досмотрел или ушёл на титрах, а дальше ничего нет: страница тайтла спросит, понравилось ли
onBeforeRouteLeave(() => { if (skips.due.value && !upcoming.value && s.value && !s.value.extra) ui.finished = titleId.value })
// Фильм кончился — возвращаемся к его странице
watch(p.ended, (e) => {
  if (!e) return
  if (sleep.mode.value === 'end') { sleep.set('off'); ui.toast(t('sleep.done'), { long: true }); return }
  if (repeating.value) { p.place(0); p.play(); return }
  if (!upcoming.value) setTimeout(() => { if (p.ended.value) exit() }, 1500)
})

// ─── Нажатия по кадру: мышь — пауза, палец — показать управление, двойное — ±10 с или весь экран ───
const flash = ref<'back' | 'fwd' | null>(null)
let tap: ReturnType<typeof setTimeout> | undefined
// В Safari у click нет pointerType: чем нажали, помним с pointerdown
const finger = ref(false)
const backStep = computed(() => prefs.value.skipBackMs)
const fwdStep = computed(() => prefs.value.skipForwardMs)
function jump(ms: number) {
  p.seek(p.time.value + ms)
  flash.value = null
  nextTick(() => { flash.value = ms < 0 ? 'back' : 'fwd' })
  wake()
}
function hit(e: MouseEvent) {
  autoplayed.value = 0
  const touch = finger.value
  if (sheet.value) { sheet.value = null; return }
  if (tap) {
    clearTimeout(tap); tap = undefined
    if (!touch) { fullscreen(); return }
    const r = (e.currentTarget as Element).getBoundingClientRect()
    const x = turned.value ? (e.clientY - r.top) / r.height : (e.clientX - r.left) / r.width
    if (x < 0.35) jump(-backStep.value)
    else if (x > 0.65) jump(fwdStep.value)
    else p.toggle()
    return
  }
  tap = setTimeout(() => {
    tap = undefined
    if (!touch) p.toggle()
    else if (idle.value) wake()
    else if (!p.paused.value) idle.value = true
  }, 230)
}

// ─── Полный экран и картинка в картинке ───
// Разворачиваем всю страницу: меню, окна и уведомления лежат рядом с плеером, а не в нём, и поверх него одного их не видно
const { isFullscreen, isSupported: canFull, toggle: toggleFull, exit: exitFull } = useFullscreen()
onBeforeUnmount(() => { if (isFullscreen.value) exitFull().catch(() => {}) })
const full = computed(() => isFullscreen.value || turned.value)
async function fullscreen() {
  if (canFull.value) {
    const phone = upright.value
    await toggleFull()
    // Android: кино сразу ложится набок; где поворот запретить нельзя, остаётся как есть
    if (phone && isFullscreen.value) await (screen.orientation as ScreenOrientation & { lock?: (o: string) => Promise<void> }).lock?.('landscape').catch(() => {})
  }
  else if (upright.value) { turned.value = !turned.value; wake() }
}
useHead({ htmlAttrs: { class: computed(() => (turned.value ? 'is-turned-player' : '')) } })
const canPip = computed(() => !!video.value && document.pictureInPictureEnabled)
async function pip() {
  try { await (document.pictureInPictureElement ? document.exitPictureInPicture() : video.value?.requestPictureInPicture()) }
  catch { ui.toast(t('player.noPip')) }
}
// Safari: видео на телевизор. Кнопка — только когда есть куда
type Air = HTMLVideoElement & { webkitShowPlaybackTargetPicker?: () => void }
const canAir = ref(false)
onMounted(() => { video.value?.addEventListener('webkitplaybacktargetavailabilitychanged', (e) => { canAir.value = (e as Event & { availability?: string }).availability === 'available' }) })
const airplay = () => (video.value as Air | null)?.webkitShowPlaybackTargetPicker?.()
// «Сразу на весь экран»: браузер разрешает это только вслед за нажатием
onMounted(() => { if (prefs.value.autoFullscreen && canFull.value && !upright.value && navigator.userActivation?.isActive) toggleFull().catch(() => {}) })
// Телефон повернули — на экране только кино
watch(stacked, (st) => { if (st && isFullscreen.value) toggleFull() })

// ─── Клавиши: по e.code, чтобы работали в любой раскладке ───
function stepRate(d: number) {
  const r = SPEEDS[clamp(SPEEDS.indexOf(p.rate.value) + d, 0, SPEEDS.length - 1)]!
  p.setRate(r)
  ui.toast(t('player.speedNow', { r: r.toLocaleString(fmt.locale.value) }), { key: 'rate' })
}
// ─── Главы, кадр, статистика, подсказка клавиш ───
const chapters = computed(() => s.value?.chapters ?? [])
const chapter = computed(() => chapters.value.findLast(c => c.startMs <= p.time.value) ?? null)
function toChapter(by: 1 | -1) {
  const list = chapters.value
  if (!list.length) return
  const i = chapter.value ? list.indexOf(chapter.value) : -1
  // Назад: сперва к началу этой главы, как «предыдущая» в музыке
  const to = by > 0 ? list[i + 1] : p.time.value - (chapter.value?.startMs ?? 0) > 3000 ? chapter.value : list[i - 1]
  if (to) { p.seek(to.startMs); ui.toast(to.title || t('player.chapterN', { n: list.indexOf(to) + 1 }), { key: 'chapter' }) }
}
const fit = ref<Fit>('auto')
function nextFit() { fit.value = FITS[(FITS.indexOf(fit.value) + 1) % FITS.length]!; ui.toast(t(`player.fits.${fit.value}`), { key: 'fit' }) }
const canvas = useTemplateRef<HTMLCanvasElement>('canvas')
const up = useUpscale(p, video, canvas, computed(() => fit.value === 'cover'))
const stats = ref(false)
const help = ref(false)
/** Пока двигают ползунки, субтитры на видео уже новые */
const subLive = ref<SubtitleStyle | null>(null)
const subStyle = computed(() => subCss(subLive.value ?? auth.prefs.subtitleStyle))

// ─── Пульт с другого своего устройства ───
const stopRemote = live.listen((c: DeviceCommand) => {
  if (c.type === 'play' && c.titleId) { const w = { titleId: c.titleId, episodeId: c.episodeId ?? undefined }; start(w, { at: c.positionMs }); place(w) }
  else if (c.type === 'play') p.play()
  else if (c.type === 'pause') p.pause()
  else if (c.type === 'seek' && c.positionMs != null) p.seek(c.positionMs)
  else if (c.type === 'volume' && c.volume != null) p.setVolume(c.volume)
  else if (c.type === 'stop') exit()
  else return false
  wake()
  return true
})
onBeforeUnmount(stopRemote)
/** Уехало на телевизор — здесь останавливаем */
function sent() { p.pause(); sheet.value = null }

let lastSub: string | null = null
function toggleSubs() {
  const list = s.value?.subtitles ?? []
  const cur = p.subtitle.value
  if (cur) { lastSub = cur.id; p.pickSubtitle(null) }
  else p.pickSubtitle(list.find(x => x.id === lastSub) ?? list.find(x => !x.forced) ?? list[0] ?? null)
  ui.toast(t('player.subsNow', { name: fmt.subShort(p.subtitle.value) }), { key: 'subs' })
}
useEventListener(window, 'keydown', (e: KeyboardEvent) => {
  if (e.metaKey || e.ctrlKey || e.altKey || ui.menu || (e.target as Element).closest('input, textarea, [role="listbox"]')) return
  autoplayed.value = 0
  const onButton = !!(e.target as Element).closest('button, a, [role="radio"]') && !(e.target as Element).closest('.frame__hit')
  const act: Record<string, () => void> = {
    Space: () => p.toggle(), KeyK: () => p.toggle(),
    ArrowLeft: () => jump(-backStep.value), KeyJ: () => jump(-backStep.value), ArrowRight: () => jump(fwdStep.value), KeyL: () => jump(fwdStep.value),
    Comma: () => p.frame(-1), Period: () => p.frame(1), PageUp: () => toChapter(-1), PageDown: () => toChapter(1), Home: () => p.seek(0),
    ArrowUp: () => p.setVolume(p.volume.value + 0.05), ArrowDown: () => p.setVolume(p.volume.value - 0.05),
    KeyM: () => p.toggleMute(), KeyF: () => fullscreen(), KeyI: () => pip(), KeyS: () => skips.skipNow(),
    KeyN: () => next(), KeyP: () => previous.value?.go(), KeyZ: () => nextFit(), KeyD: () => { stats.value = !stats.value }, KeyQ: () => { if (inQueue.value) openSheet('queue') }, KeyC: () => toggleSubs(), KeyA: () => openSheet('tracks'), KeyT: () => { if (room.value) openSheet('together') }, KeyX: () => { if (room.value && together.stickersOn.value) throwing() },
    KeyE: () => { if (ep.value) openSheet('episodes') },
    Escape: () => { if (aiming.value) { if (stickers.armed.value) stickers.armed.value = null; else stickers.open.value = false } else if (help.value) help.value = false; else if (sheet.value) sheet.value = null; else if (!isFullscreen.value) back() },
  }
  if (e.key === '?' || (e.shiftKey && e.code === 'Slash')) { e.preventDefault(); help.value = !help.value; return }
  if (e.shiftKey && (e.code === 'Period' || e.code === 'Comma')) { stepRate(e.code === 'Period' ? 1 : -1); return }
  if (/^Digit\d$/.test(e.code) && !e.shiftKey) { p.seek(p.durationMs.value * Number(e.code.slice(5)) / 10); wake(); return }
  const fn = act[e.code]
  if (!fn || (onButton && e.code === 'Space')) { wake(); return }
  // В открытой панели стрелки прокручивают список; у «Смотреть вместе» списка нет
  if (sheet.value && sheet.value !== 'together' && e.code.startsWith('Arrow')) return
  e.preventDefault()
  if (e.repeat && !e.code.startsWith('Arrow')) return
  fn()
  wake()
})

// ─── Системные кнопки: наушники, экран блокировки ───
watch(s, (x) => {
  if (!('mediaSession' in navigator) || !x) return
  const art = x.episode?.still ?? x.title.backdrop ?? x.title.poster
  navigator.mediaSession.metadata = new MediaMetadata({ title: x.episode ? epTitle.value : heading.value, artist: x.episode ? x.title.title : '', artwork: art ? [{ src: new URL(imgUrl(art, 512)!, location.href).href, sizes: '512x288' }] : [] })
  const on = (a: MediaSessionAction, fn: MediaSessionActionHandler | null) => { try { navigator.mediaSession.setActionHandler(a, fn) } catch { /* браузер не знает такого действия */ } }
  on('play', () => { p.play() }); on('pause', () => p.pause())
  on('seekbackward', d => p.seek(p.time.value - (d.seekOffset ? d.seekOffset * 1000 : backStep.value))); on('seekforward', d => p.seek(p.time.value + (d.seekOffset ? d.seekOffset * 1000 : fwdStep.value)))
  on('seekto', (d) => { if (d.seekTime != null) p.seek(d.seekTime * 1000) })
  on('nexttrack', upcoming.value ? () => next() : null); on('previoustrack', previous.value ? () => previous.value?.go() : null)
})
watchThrottled(p.time, (ms) => { try { navigator.mediaSession?.setPositionState({ duration: p.durationMs.value / 1000, position: Math.min(ms, p.durationMs.value) / 1000, playbackRate: p.rate.value }) } catch { /* длительность ещё неизвестна */ } }, { throttle: 5000 })
onBeforeUnmount(() => { if ('mediaSession' in navigator) navigator.mediaSession.metadata = null })

/** Отказ, а не поломка: повторять незачем или рано */
const refused = computed(() => { const e = p.error.value; return e instanceof ApiFailure ? (e.status === 410 || e.status === 403 ? 'stopped' : e.code === 'streams_limit' ? 'limit' : null) : null })
const others = computed(() => { const e = p.error.value; return refused.value === 'limit' && e instanceof ApiFailure ? e.more?.playing ?? [] : [] })
const errorText = computed(() => {
  const e = p.error.value
  if (!(e instanceof ApiFailure)) return t('err.common')
  return e.status === -1 ? t(e.code === 'unsupported' ? 'player.unsupported' : 'player.broken') : fmt.error(e)
})
const busy = computed(() => (p.opening.value || p.waiting.value) && !gate.value)
const volIcon = computed(() => (p.muted.value ? 'ph:speaker-slash' : p.volume.value < 0.5 ? 'ph:speaker-low' : 'ph:speaker-high'))
const tabs = computed(() => [...(room.value ? [{ id: 'together' as const, label: t('room.tab') }] : []), { id: 'tracks' as const, label: t(room.value ? 'tracks.audio' : 'tracks.both') }, ...(inQueue.value ? [{ id: 'queue' as const, label: t('que.title') }] : []), ...(ep.value ? [{ id: 'episodes' as const, label: t('title.episodes') }] : []), ...(chapters.value.length ? [{ id: 'chapters' as const, label: t('player.chapters') }] : []), { id: 'more' as const, label: t('player.more') }])
const speed = computed(() => p.rate.value.toLocaleString(fmt.locale.value))
const sheetTitle = computed(() => (sheet.value === 'episodes' ? t('title.episodes') : sheet.value === 'queue' ? t('que.title') : sheet.value === 'chapters' ? t('player.chapters') : sheet.value === 'remote' ? t('remote.on') : sheet.value === 'together' ? t('room.act') : sheet.value === 'more' ? t('player.more') : t('tracks.both')))
</script>

<template>
  <div ref="root" class="player" :class="{ 'is-playing': !p.paused.value || busy, 'is-idle': idle, 'has-sheet': sheet && sheet !== 'more', 'has-party': sheet === 'together', 'is-stacked': stacked, 'is-short': short, 'is-turned': turned, 'is-aiming': aiming }" :data-fit="fit" :style="subStyle" @pointermove="stir" @pointerdown="stir">
    <div class="frame">
      <div class="frame__video"><video ref="video" playsinline preload="auto" crossorigin="use-credentials" /><canvas v-show="up.shown.value" ref="canvas" aria-hidden="true" /></div>
      <SubtitleLayer v-if="s && !p.opening.value" :key="s.id" :video="video" :sub="p.subtitle.value && s.burnedSubtitleId !== p.subtitle.value.id ? p.subtitle.value : null" :fonts="s.fonts" :time="p.time.value" :offset="p.subtitleOffset.value" :duration="p.durationMs.value" />
      <button class="frame__hit" type="button" tabindex="-1" :aria-label="$t(p.paused.value ? 'act.watch' : 'player.pause')" @pointerdown="finger = $event.pointerType === 'touch'" @click="hit" />

      <div v-if="flash" :key="p.time.value > 0 ? flash : ''" class="flash" :class="`flash--${flash}`" aria-hidden="true" @animationend="flash = null"><Ic :n="flash === 'back' ? 'ph:rewind-fill' : 'ph:fast-forward-fill'" /><span>{{ Math.round((flash === 'back' ? backStep : fwdStep) / 1000) }}</span></div>
      <div v-if="busy && !p.error.value" class="frame__busy" role="status" :aria-label="$t('player.loading')"><Ic n="ph:circle-notch" class="spin" /><p v-if="note" class="frame__note">{{ note }}</p></div>
      <p v-if="roomNote && !busy && !together.blocked.value" class="frame__room" role="status">{{ roomNote }}</p>
      <ChatOver v-if="room" :together="together" :lines="chatOver" />
      <StickerLayer v-if="room" :together="together" :stickers="stickers" :video="video" :volume="p.muted.value ? 0 : p.volume.value" />
      <StickerTray v-if="aiming && !stacked" :stickers="stickers" />

      <div v-if="s && !p.error.value" class="pause-info" :aria-hidden="!p.paused.value">
        <p class="pause-info__eyebrow">{{ $t('player.youWatch') }}</p><p class="pause-info__show">{{ heading }}</p>
        <p v-if="ep" class="pause-info__ep">{{ epTitle }}</p><p v-if="overview" class="pause-info__desc">{{ overview }}</p>
      </div>

      <div class="pl-top">
        <button class="icon-btn" type="button" :aria-label="$t('act.back')" @click="back"><Ic n="ph:arrow-left" /></button>
        <div v-if="s" class="pl-top__title"><span v-if="ep" class="pl-top__show">{{ s.title.title }}</span><span class="pl-top__ep">{{ ep ? epTitle : heading }}</span></div>
      </div>
      <PlayerStats v-if="stats && s" :p="p" :up="up" @close="stats = false" />
      <KeysHelp v-if="help" :back="backStep" :fwd="fwdStep" @close="help = false" />

      <div v-if="p.error.value" class="player__error">
        <Glyph class="state__glyph" /><h1 class="state__title">{{ $t(refused ? `player.refused.${refused}` : 'player.failed') }}</h1><p class="state__text">{{ errorText }}</p>
        <ul v-if="others.length" class="state__list"><li v-for="o in others" :key="o.id"><Dots :parts="[o.title, o.episode, o.device]" /></li></ul>
        <div class="state__actions"><button v-if="refused !== 'stopped'" class="btn btn--play" type="button" @click="p.retry()"><Ic n="ph:arrow-clockwise" /><span>{{ $t('act.retry') }}</span></button><button class="btn btn--ghost" type="button" @click="exit">{{ $t('act.back') }}</button></div>
      </div>

      <template v-if="s && !p.error.value">
        <div class="skip-wrap" :class="{ 'is-fresh': skips.fresh.value }"><SkipButton v-if="skips.button.value" :key="skips.button.value.id" :type="skips.button.value.type" @click="skips.skipNow()" /></div>
        <div v-if="showNext" class="nextup-wrap"><NextUp v-if="upcoming" :key="s.id" :still="upcoming.still" :secret="upcoming.secret" :title="upcoming.title" :eyebrow="upcoming.eyebrow" :label="$t(inQueue ? 'que.next' : 'title.nextEp')" :running="counting" :ended="p.ended.value" @next="next(counting)" @credits="creditsKept = true" /></div>

        <div class="pl-bottom">
          <TimeLine :time="p.time.value" :buffered="p.buffered.value" :duration="p.durationMs.value" :markers="skips.markers.value" :storyboard="s.storyboard" :chapters="chapters" @chapters="openSheet('chapters')" @seek="p.seek($event); wake()" @hold="holding = $event" />
          <div class="ctrl">
            <div class="ctrl__group">
              <button class="icon-btn" type="button" :aria-label="$t('player.backN', { n: backStep / 1000 })" aria-keyshortcuts="ArrowLeft" @click="jump(-backStep)"><Ic n="ph:arrow-counter-clockwise" /><b class="jump__n">{{ backStep / 1000 }}</b></button>
              <button class="icon-btn icon-btn--lg ctrl__play" type="button" :aria-label="$t(p.paused.value ? 'act.watch' : 'player.pause')" aria-keyshortcuts="Space" @click="p.toggle()"><Ic :n="p.paused.value ? 'ph:play-fill' : 'ph:pause-fill'" /></button>
              <button class="icon-btn" type="button" :aria-label="$t('player.fwdN', { n: fwdStep / 1000 })" aria-keyshortcuts="ArrowRight" @click="jump(fwdStep)"><Ic n="ph:arrow-clockwise" /><b class="jump__n">{{ fwdStep / 1000 }}</b></button>
              <div class="vol"><button class="icon-btn" type="button" :aria-label="$t(p.muted.value ? 'player.unmute' : 'player.mute')" aria-keyshortcuts="M" @click="p.toggleMute()"><Ic :n="volIcon" /></button><input class="vol__range" type="range" min="0" max="1" step="0.01" :value="p.muted.value ? 0 : p.volume.value" :style="{ '--v': `${(p.muted.value ? 0 : p.volume.value) * 100}%` }" :aria-label="$t('player.volume')" @input="p.setVolume(Number(($event.target as HTMLInputElement).value))" @keydown.stop></div>
            </div>
            <div class="ctrl__group ctrl__group--end">
              <button v-if="upcoming" class="icon-btn" type="button" :aria-label="$t(inQueue ? 'que.next' : 'title.nextEp')" aria-keyshortcuts="N" @click="next()"><Ic n="ph:skip-forward-fill" /></button>
              <button v-if="inQueue" class="chip-btn" :class="{ 'is-open': sheet === 'queue' }" type="button" :aria-expanded="sheet === 'queue'" :aria-label="$t('que.title')" @click="openSheet('queue')"><Ic n="ph:queue" /><span>{{ $t('que.title') }}</span></button>
              <button v-if="ep && !inQueue" class="chip-btn" :class="{ 'is-open': sheet === 'episodes' }" type="button" :aria-expanded="sheet === 'episodes'" :aria-label="$t('title.episodes')" @click="openSheet('episodes')"><Ic n="ph:cards" /><span>{{ $t('title.episodes') }}</span></button>
              <button class="chip-btn" :class="{ 'is-open': sheet === 'tracks' }" type="button" :aria-expanded="sheet === 'tracks'" :aria-label="$t('tracks.both')" @click="openSheet('tracks')"><Ic n="ph:subtitles" /><span>{{ fmt.audioShort(p.audio.value) }} · {{ fmt.lower(fmt.subShort(p.subtitle.value)) }}</span></button>
              <button v-if="room" class="chip-btn chip-btn--room" :class="{ 'is-open': sheet === 'together' }" type="button" :aria-expanded="sheet === 'together'" :aria-label="together.unread.value ? $t('room.unread', { n: together.unread.value }) : $t('room.act')" aria-keyshortcuts="T" @click="openSheet('together')"><Ic n="ph:chat-circle" :class="{ 'has-dot': together.unread.value }" /><b>{{ room.people.length }}</b></button>
              <button v-if="room && together.stickersOn.value" class="icon-btn" type="button" :aria-label="$t('stick.title')" :title="$t('stick.title')" :aria-expanded="stickers.open.value" aria-keyshortcuts="X" @click="throwing"><Ic n="ph:sticker" /></button>
              <button class="chip-btn chip-btn--room" :class="{ 'is-open': sheet === 'more' }" type="button" :aria-expanded="sheet === 'more'" :aria-label="p.rate.value === 1 ? $t('player.more') : `${$t('player.more')}. ${$t('player.speedNow', { r: speed })}`" :title="$t('player.more')" @click="openSheet('more')"><Ic n="ph:gear-six" /><b v-if="p.rate.value !== 1">{{ speed }}×</b></button>
              <button v-if="canAir" class="icon-btn" type="button" aria-label="AirPlay" title="AirPlay" @click="airplay"><Ic n="ph:airplay" /></button>
              <button v-if="canPip" class="icon-btn ctrl__pip" type="button" :aria-label="$t('player.pip')" aria-keyshortcuts="I" @click="pip"><Ic n="ph:picture-in-picture" /></button>
              <button v-if="canFull || upright" class="icon-btn" type="button" :aria-label="$t(full ? 'player.exitFull' : 'player.full')" aria-keyshortcuts="F" @click="fullscreen"><Ic :n="full ? 'ph:corners-in' : 'ph:corners-out'" /></button>
            </div>
          </div>
          <button v-if="stacked" class="icon-btn pl-full" type="button" :aria-label="$t('player.full')" @click="fullscreen"><Ic n="ph:corners-out" /></button>
        </div>

        <aside v-if="sheet === 'more' && !stacked" class="pl-pop" :aria-label="sheetTitle"><MoreMenu v-model:markers="skips.markers.value" v-model:fit="fit" v-model:stats="stats" :p="p" :up="up" :sleep="sleep" :queued="inQueue" @together="startRoom" @remote="sheet = 'remote'" @keys="help = true; sheet = null" /></aside>
        <aside v-else-if="sheet && !stacked" class="sheet" :class="{ 'sheet--party': sheet === 'together' }" :aria-label="sheetTitle">
          <div class="sheet__head"><h2 class="sheet__h">{{ sheetTitle }}</h2><button class="icon-btn" type="button" :aria-label="$t('act.close')" @click="sheet = null"><Ic n="ph:x" /></button></div>
          <EpisodesPanel v-if="sheet === 'episodes' && ep" :title-id="titleId" :current="ep" :time="p.time.value" @pick="goTo" />
          <QueuePanel v-else-if="sheet === 'queue'" @pick="playItem" />
          <ChaptersPanel v-else-if="sheet === 'chapters'" :chapters="chapters" :current="chapter" @pick="p.seek($event)" />
          <RemotePanel v-else-if="sheet === 'remote'" :what="{ titleId, episodeId: ep?.id, positionMs: p.time.value, title: heading }" @sent="sent" />
          <TogetherPanel v-else-if="sheet === 'together' && room" :room="room" :together="together" :stickers="stickers" @leave="leaveRoom" />
          <TracksPanel v-else v-model:sub-live="subLive" :p="p" />
        </aside>
      </template>

      <div v-if="asking" class="player__ask"><h2 class="state__title">{{ $t('player.still') }}</h2><div class="state__actions"><button class="btn btn--play" type="button" @click="still"><Ic n="ph:play-fill" /><span>{{ $t('player.stillYes') }}</span></button><button class="btn btn--ghost" type="button" @click="exit">{{ $t('player.stillNo') }}</button></div></div>
      <div v-else-if="gate" class="player__ask player__ask--gate"><FadeImg v-if="gate.title.backdrop" class="player__cover" :src="imgUrl(gate.title.backdrop, 1280)" /><p class="eyebrow">{{ $t('room.calls', { name: gate.host.name }) }}</p><h2 class="state__title">{{ gate.title.title }}</h2><p class="state__text">{{ [gate.episode && fmt.seasonEp(gate.episode.season, gate.episode.number), gate.episode && !hidden(gate.episode) && gate.episode.title].filter(Boolean).join(' · ') }}</p><div class="state__actions"><button class="btn btn--play" type="button" @click="enter(gate.id)"><Ic n="ph:play-fill" /><span>{{ $t('room.join') }}</span></button><button class="btn btn--ghost" type="button" @click="exit">{{ $t('act.back') }}</button></div><a v-if="apple" class="player__app" :href="`dalycinema://watch/${gate.title.id}?room=${gate.id}`">{{ $t('room.app') }}</a></div>
      <div v-else-if="together.blocked.value" class="player__ask"><h2 class="state__title">{{ $t('room.tap') }}</h2><div class="state__actions"><button class="btn btn--play" type="button" @click="together.unblock()"><Ic n="ph:play-fill" /><span>{{ $t('act.watch') }}</span></button></div></div>
      <!-- Лежачий плеер повёрнут, и всё, что поверх, поворачиваем вместе с ним -->
      <template v-if="turned"><ToastHost /><MenuHost /></template>
    </div>

    <div v-if="stacked && s" class="pl-info">
      <p v-if="ep" class="eyebrow">{{ s.title.title }} · {{ fmt.seasonEp(ep.season, ep.number) }}</p>
      <h1 class="pl-info__title">{{ ep ? ep.title || $t('fmt.episode', { n: ep.number }) : heading }}</h1>
      <p v-if="overview" class="pl-info__desc">{{ overview }}</p>
      <div v-if="skips.markers.value.length" class="mkchips scroll-x"><button v-for="m in skips.markers.value" :key="m.id" type="button" class="chip" :aria-pressed="m === skips.current.value" @click="p.seek(m.startMs)"><b>{{ clock(m.startMs) }}</b>{{ $t(`marker.${m.type}`) }}</button></div>
      <div class="tabs scroll-x" role="tablist"><button v-for="x in tabs" :key="x.id" type="button" role="tab" :aria-selected="tab === x.id" @click="tab = x.id">{{ x.label }}</button></div>
      <div class="tabs__panel" role="tabpanel">
        <EpisodesPanel v-if="tab === 'episodes' && ep" :title-id="titleId" :current="ep" :time="p.time.value" @pick="goTo" />
        <QueuePanel v-else-if="tab === 'queue' && inQueue" class="pt-4" @pick="playItem" />
        <ChaptersPanel v-else-if="tab === 'chapters' && chapters.length" class="pt-4" :chapters="chapters" :current="chapter" @pick="p.seek($event)" />
        <div v-else-if="tab === 'remote'" class="pt-6"><RemotePanel :what="{ titleId, episodeId: ep?.id, positionMs: p.time.value, title: heading }" @sent="sent" /></div>
        <div v-else-if="tab === 'more'" class="pt-2"><MoreMenu v-model:markers="skips.markers.value" v-model:fit="fit" v-model:stats="stats" :p="p" :up="up" :sleep="sleep" :queued="inQueue" stacked @together="startRoom" @remote="tab = 'remote'" /></div>
        <div v-else-if="tab === 'together' && room" class="pt-6"><StickerTray v-if="aiming" class="mb-4" :stickers="stickers" /><TogetherPanel :room="room" :together="together" :stickers="stickers" @leave="leaveRoom" /></div>
        <TracksPanel v-else v-model:sub-live="subLive" :p="p" />
      </div>
    </div>
  </div>
</template>

import type { Room, RoomHear, RoomLine, RoomSay, StickerThrow } from '~/api/types'
import { ApiFailure, api, type Socket } from '~/api/client'
import type { Player } from './usePlayer'

const TICK_MS = 250
const PING_MS = 5000
/** Столько тишины — и связь считаем оборванной: сам браузер замечает это через минуты */
const DEAD_MS = 13_000
/** Короткую подгрузку после перемотки не объявляем: из-за неё остановились бы все */
const NOT_READY_MS = 400

/** Комнаты, созданные здесь: место в них задаёт создатель, а не наоборот */
const fresh = new Set<string>()

/** Создать комнату или показать, почему не вышло */
export function useRooms() {
  const { busy, act } = useAct()
  async function create(titleId: string, episodeId?: string | null): Promise<Room | null> {
    let made: Room | null = null
    await act(async () => { made = await api.post<Room>('/rooms', { titleId, episodeId: episodeId ?? undefined }); fresh.add(made.id) })
    return made
  }
  return { busy, create }
}
export const roomLink = (r: Pick<Room, 'id' | 'title' | 'episode'>) => ({ path: `/watch/${r.title.id}`, query: { ...(r.episode && { e: r.episode.id }), room: r.id } })

/** Комната в плеере: связь, часы и общее место. Управление плеера, пока он в комнате, идёт сюда */
export function useTogether(p: Player, video: Readonly<Ref<HTMLVideoElement | null>>, o: { gone: () => void }) {
  const { t } = useI18n()
  const auth = useAuth()
  const ui = useUi()
  const fmt = useFmt()
  const room = shallowRef<Room | null>(null)
  const linked = ref(false)
  /** Браузер не начинает звук без нажатия */
  const blocked = ref(false)
  const waits = computed(() => (room.value ? waitsFor(room.value, auth.me?.id) : []))

  // ─── Чат ───
  const chat = shallowRef<RoomLine[]>([])
  const draft = ref('')
  /** Панель с чатом открыта: непрочитанного нет, и поверх видео ничего не показываем */
  const reading = ref(false)
  const seen = ref('')
  const unread = computed(() => (reading.value ? 0 : chat.value.filter(m => m.id > seen.value && m.by !== auth.me?.id).length))
  /** Последние сообщения поверх видео и реакции, пока летят */
  const latest = shallowRef<RoomLine[]>([])
  const faces = shallowRef<{ id: number, emoji: string, name: string, shift: number }[]>([])
  let talked = false
  let flown = 0
  const read = () => { seen.value = chat.value.at(-1)?.id ?? seen.value }
  // Заблокировали — сказанное этим человеком уходит сразу; разблокировали — сервер пришлёт его снова
  const safety = useSafety()
  const allowed = (m: { by: string }) => !safety.hidden.has(m.by)
  watch(() => safety.hidden, () => { chat.value = chat.value.filter(allowed); latest.value = latest.value.filter(allowed) })
  watch(reading, (r) => { read(); if (r) latest.value = [] })
  function hearLines(lines: RoomLine[]) {
    const was = chat.value
    chat.value = addLines(was, lines.filter(allowed))
    // Разговор до нашего прихода — не новость
    const before = !talked
    talked = true
    if (before || reading.value) { read(); return }
    const now = chat.value.filter(m => !was.includes(m) && m.by !== auth.me?.id).slice(-3)
    if (!now.length) return
    latest.value = [...latest.value, ...now].slice(-3)
    setTimeout(() => { latest.value = latest.value.filter(m => !now.includes(m)) }, 7000)
  }
  function fly(by: string, emoji: string) {
    const one = { id: ++flown, emoji, name: room.value?.people.find(x => x.id === by)?.name ?? '', shift: (flown % 4) * 34 }
    faces.value = [...faces.value, one].slice(-12)
    setTimeout(() => { faces.value = faces.value.filter(f => f !== one) }, 2600)
  }
  // ─── Стикеры ───
  const stuck = shallowRef<StickerThrow[]>([])
  const stickersOn = useSettings().part('together', 'stickers')
  function stick(s: StickerThrow) {
    if (!stickersOn.value) return
    const show = (ms = STICK_MS) => {
      s.life = ms
      stuck.value = [...stuck.value, s].slice(-10)
      setTimeout(() => { stuck.value = stuck.value.filter(x => x.id !== s.id) }, ms)
    }
    if (s.sticker.clipUrl) { film(s, show); return }
    if (!s.sticker.imageUrl?.startsWith('http')) { show(); return }
    // Гифка едет издалека: показываем, когда доехала, иначе пять секунд висела бы пустота. Опоздала — шутка уже не к месту
    const img = new Image()
    const late = Date.now() + 5000
    img.referrerPolicy = 'no-referrer'
    img.onload = () => { if (room.value && Date.now() < late) show() }
    img.src = s.sticker.imageUrl
  }
  /** Клип висит, пока идёт: длину узнаём из самого видео. Не открылось — останется немая картинка */
  function film(s: StickerThrow, show: (ms?: number) => void) {
    const v = document.createElement('video')
    const late = Date.now() + 5000
    let done = false
    const go = (ms?: number) => { if (!done && room.value && Date.now() < late) show(ms); done = true }
    v.preload = 'auto'
    v.oncanplay = () => go(Math.min(CLIP_MS, (Number.isFinite(v.duration) ? v.duration : 5) * 1000 + 300))
    v.onerror = () => { s.sticker.clipUrl = null; go() }
    v.src = s.sticker.clipUrl!
  }
  let threw: number[] = []
  /** false — слишком часто: сервер такое всё равно не передаст */
  function hurl(what: { type: 'sticker', sticker: string } | Pick<Extract<RoomSay, { type: 'gif' }>, 'type' | 'gif'>, at: { x: number, y: number, size: number, angle?: number }) {
    const now = Date.now()
    threw = threw.filter(t => now - t < 6500)
    if (threw.length >= 6) { ui.toast(t('room.hush'), { key: 'hush' }); return false }
    threw.push(now)
    say({ ...what, ...at })
    return true
  }

  const write = (text: string) => say({ type: 'chat', text })
  const react = (emoji: string) => say({ type: 'react', emoji })
  function hush(text: string) { draft.value ||= text; ui.toast(t('room.hush'), { key: 'hush' }) }

  const clock = serverClock()
  const keep = keeper()
  let id: string | null = null
  let socket: Socket | null = null
  let run = 0
  let tries = 0
  let heard = 0
  let told: boolean | null = null
  let leading = false
  let first: (() => void) | null = null
  let retry: ReturnType<typeof setTimeout> | undefined

  const say = (m: RoomSay) => { if (socket?.readyState === 1) socket.send(JSON.stringify(m)) }
  /** Знаем и комнату, и который час на сервере — можно вставать на место */
  function arrived() { if (room.value && clock.known()) { first?.(); first = null } }
  const ping = () => say({ type: 'ping', t: Date.now() })
  const here = () => (room.value ? roomPosition(room.value, clock.now(Date.now()), p.durationMs.value || undefined) : 0)
  const mine = () => (video.value?.currentTime ?? 0) * 1000

  // ─── Связь ───
  function connect() {
    if (!id) return
    clearTimeout(retry)
    const own = ++run
    const s = socket = api.socket(`/rooms/${id}/live`)
    heard = Date.now()
    s.onopen = () => {
      if (own !== run) return
      told = null
      tellReady()
      // Часы сверяем сразу несколькими короткими вопросами
      for (let i = 0; i < 5; i++) setTimeout(() => { if (own === run) ping() }, i * 150)
    }
    s.onmessage = (e: MessageEvent) => {
      if (own !== run) return
      heard = Date.now()
      const m = JSON.parse(e.data as string) as RoomHear
      if (m.type === 'pong') { clock.pong(m.t, m.now, Date.now()); arrived() }
      else if (m.type === 'room') { tries = 0; linked.value = true; take(m.room) }
      else if (m.type === 'chat') hearLines(m.messages)
      else if (m.type === 'react') fly(m.by, m.emoji)
      else if (m.type === 'sticker') stick(m)
      else if (m.type === 'hush') hush(m.text)
    }
    s.onclose = () => { if (own === run) lost() }
  }
  function lost() {
    run++
    try { socket?.close() } catch { /* уже закрыт */ }
    socket = null
    linked.value = false
    clearTimeout(retry)
    retry = setTimeout(check, retryIn(tries++))
  }
  /** Комнату могли закрыть: спрашиваем, прежде чем стучаться снова */
  async function check() {
    const was = id
    if (!was) return
    try {
      const r = await api.get<Room>(`/rooms/${was}`)
      if (was !== id) return
      take(r)
      connect()
    }
    catch (e) {
      if (was !== id) return
      if (e instanceof ApiFailure && e.status === 404) { leave(); ui.toast(t('room.closed')); o.gone() }
      else lost()
    }
  }
  function take(r: Room) {
    const was = room.value
    if (was) { const names = joined(was, r); if (names.length) ui.toast(t('room.came', { names: names.join(', ') }), { key: 'room' }) }
    // С новой серией сервер ждёт всех заново: прежнее «на месте» больше не считается
    if (was && was.episode?.id !== r.episode?.id) told = false
    room.value = r
    pace(r, was)
    p.lead.value ??= { play: () => command('play'), pause: () => command('pause'), seek: ms => command('seek', ms), audio: voice, rate: setRate }
    arrived()
    tick()
  }

  /** Войти. Ждём первое состояние комнаты, но не вечно: фильм важнее. true — комнату создали здесь */
  async function join(next: string): Promise<boolean> {
    leave()
    id = next
    const own = leading = fresh.delete(next)
    alone = p.rate.value
    connect()
    await Promise.race([new Promise<void>((ok) => { first = ok }), new Promise(ok => setTimeout(ok, 5000))])
    return own
  }
  function leave() {
    id = null
    first?.()
    first = null
    run++
    clearTimeout(retry)
    try { socket?.close() } catch { /* уже закрыт */ }
    socket = null
    room.value = null
    linked.value = false
    blocked.value = false
    p.lead.value = null
    if (alone != null) p.pace(alone)
    alone = null
    askedRate = null
    clock.reset()
    asked = null
    heardAudio = ''
    tries = 0
    chat.value = []
    latest.value = []
    stuck.value = []
    draft.value = ''
    talked = false
  }

  // ─── Общее место ───
  /** Своё действие видно сразу, сервер его подтвердит */
  function command(type: 'play' | 'pause' | 'seek', ms?: number) {
    const r = room.value
    if (!r) return
    const positionMs = Math.round(ms ?? (type === 'play' ? here() : mine()))
    room.value = { ...r, state: type === 'seek' ? r.state : type === 'play' ? 'playing' : 'paused', positionMs, at: new Date(clock.now(Date.now())).toISOString() }
    if (type === 'seek') { p.place(positionMs); keep.moved(Date.now()) }
    say({ type, positionMs })
    tick()
  }
  /** Своя скорость до комнаты: вышли — вернулись к ней */
  let alone: number | null = null
  let askedRate: { rate: number, until: number } | null = null
  function setRate(rate: number) {
    const r = room.value
    if (!r) return
    askedRate = { rate, until: Date.now() + 3000 }
    // Дальше место считается с новой скоростью, поэтому сначала закрепляем нынешнее
    room.value = { ...r, positionMs: here(), at: new Date(clock.now(Date.now())).toISOString(), rate }
    p.pace(rate)
    say({ type: 'rate', rate })
  }
  /** Скорость комнаты. Создатель приносит свою */
  function pace(r: Room, was: Room | null) {
    if (leading) return
    if (askedRate && (askedRate.rate === r.rate || Date.now() > askedRate.until)) askedRate = null
    if (askedRate || p.rate.value === r.rate) return
    p.pace(r.rate)
    const by = r.people.find(x => x.id === r.rateBy)
    if (was && by) ui.toast(t('room.rate', { name: by.name, r: r.rate.toLocaleString(fmt.locale.value) }), { key: 'room' })
  }
  /** Своя озвучка, которую сервер ещё не подтвердил: его прежний ответ её не отменяет */
  let asked: { id: string, until: number } | null = null
  /** Уже включённая здесь озвучка комнаты: для этой серии и версии второй раз не ищем */
  let heardAudio = ''
  function voice(audioTrackId: string) {
    asked = { id: audioTrackId, until: Date.now() + 3000 }
    say({ type: 'audio', audioTrackId })
  }
  /** Озвучка общая: включаем такую же у себя. Нет похожей — остаётся своя */
  function tune(r: Room) {
    const want = r.audio
    const s = p.session.value
    if (!want || !s) return
    if (asked && (asked.id === want.id || Date.now() > asked.until)) asked = null
    if (asked) return
    const key = `${want.id} ${want.by} ${s.id}`
    if (key === heardAudio) return
    const again = heardAudio.startsWith(`${want.id} ${want.by} `)
    heardAudio = key
    const a = sameAudio(s.version.audio, want)
    if (!a || a.id === p.audioId.value) return
    p.pickAudio(a, true)
    if (!again) ui.toast(t('room.audio', { name: want.by, audio: fmt.audioShort(a) }), { key: 'room' })
  }
  function episode(episodeId: string) { say({ type: 'episode', episodeId }) }

  let stopping = false
  function halt(v: HTMLVideoElement) { if (!v.paused) { stopping = true; v.pause() } }
  let starting = false
  function start(v: HTMLVideoElement) {
    if (starting || blocked.value) return
    starting = true
    v.play().catch((e: Error) => { if (e.name === 'NotAllowedError') blocked.value = true }).finally(() => { starting = false })
  }
  function unblock() { blocked.value = false; if (video.value) start(video.value) }

  const settled = () => !p.opening.value && !p.error.value && !!p.session.value && (p.session.value.episode?.id ?? null) === (room.value?.episode?.id ?? null)
  function tick() {
    const r = room.value
    const v = video.value
    if (!r || !v || !settled()) return
    if (!leading) tune(r)
    if (leading) {
      // Комната только что создана: приводим её к своему месту
      if (!linked.value || v.readyState < 1) return
      leading = false
      command('seek', mine())
      command('play')
      if (p.audioId.value) voice(p.audioId.value)
      if (p.rate.value !== r.rate) setRate(p.rate.value)
      return
    }
    const want = here()
    if (r.state === 'paused') {
      halt(v)
      v.playbackRate = r.rate
      if (!v.seeking && Math.abs(mine() - want) > 120) { p.place(want); keep.moved(Date.now()) }
      return
    }
    if (p.ended.value || want >= p.durationMs.value - 500) return
    if (v.paused) { start(v); return }
    if (v.seeking || v.readyState < 3 || !clock.known()) return
    p.drift.ms = Math.round(mine() - want)
    const { rate, seek } = keep.next((mine() - want) / r.rate, Date.now())
    if (seek != null) p.place(want + seek * r.rate)
    if (v.playbackRate !== rate * r.rate) v.playbackRate = rate * r.rate
  }

  // ─── Готовность ───
  const ready = computed(() => settled() && !p.waiting.value && !blocked.value)
  let doubt: ReturnType<typeof setTimeout> | undefined
  function tellReady() { if (told !== ready.value) { told = ready.value; say({ type: 'ready', ready: told }) } }
  watch(ready, (r) => { clearTimeout(doubt); if (r) tellReady(); else doubt = setTimeout(tellReady, NOT_READY_MS) })

  // Паузу нажали не у нас: наушники, картинка в картинке. Свёрнутая вкладка сама пауза — не решение для всех
  const outside = () => room.value && !leading && settled() && (!document.hidden || !!document.pictureInPictureElement)
  useEventListener(video, 'pause', () => {
    if (stopping) { stopping = false; return }
    if (outside() && room.value!.state === 'playing' && !video.value!.ended) command('pause')
  })
  useEventListener(video, 'play', () => { if (!starting && outside() && room.value!.state === 'paused') command('play') })

  useIntervalFn(tick, TICK_MS)
  useIntervalFn(() => {
    if (!id || !socket) return
    if (Date.now() - heard > DEAD_MS) lost()
    else ping()
  }, PING_MS)
  useEventListener(window, 'online', () => { if (id && !linked.value) { tries = 0; clearTimeout(retry); check() } })
  onBeforeUnmount(() => { clearTimeout(doubt); leave() })

  return { room, linked, blocked, waits, join, leave, episode, unblock, position: here, chat, draft, reading, unread, latest, faces, write, react, stuck, stickersOn, hurl }
}
export type Together = ReturnType<typeof useTogether>

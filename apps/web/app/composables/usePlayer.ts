import type Hls from 'hls.js'
import type { AudioTrack, ClientCaps, FlowTrouble, PlaybackRequest, PlaybackSession, Quality, SubtitleTrack } from '~/api/types'
import { ApiFailure, api } from '~/api/client'

type NativeAudio = { label: string, enabled: boolean }
type AppleVideo = HTMLVideoElement & { audioTracks?: ArrayLike<NativeAudio> & { onaddtrack: (() => void) | null }, webkitDisplayingFullscreen?: boolean, webkitPresentationMode?: string, webkitCurrentPlaybackTargetIsWireless?: boolean }

export interface OpenOptions { titleId: string, episodeId?: string | null, versionId?: string | null, releaseId?: string | null, audioTrackId?: string | null, subtitleTrackId?: string | null, quality?: Quality | null, extraId?: string | null, at?: number, paused?: boolean }

/** Кто управляет вместо кнопок: в комнате пауза и перемотка — общие */
export interface Lead { play: () => void, pause: () => void, seek: (ms: number) => void, /** озвучка — на всех */ audio: (id: string) => void, rate: (r: number) => void }

const REPORT_MS = 10_000
const LOAD = { default: { maxTimeToFirstByteMs: 30_000, maxLoadTimeMs: 90_000, timeoutRetry: { maxNumRetry: 3, retryDelayMs: 500, maxRetryDelayMs: 4000 }, errorRetry: { maxNumRetry: 4, retryDelayMs: 700, maxRetryDelayMs: 6000 } } }
/** Сегмент из раздачи готовится до 90 с: раньше запрос не бросаем, ошибку сервера повторяем дольше */
const PATIENT = { default: { ...LOAD.default, maxTimeToFirstByteMs: 100_000, maxLoadTimeMs: 150_000, errorRetry: { maxNumRetry: 8, retryDelayMs: 1000, maxRetryDelayMs: 8000 } } }

/** Сессия воспроизведения: видео, hls.js или Safari, дорожки, отчёт о месте. Без разметки */
export function usePlayer(video: Readonly<Ref<HTMLVideoElement | null>>) {
  const ui = useUi()
  const fmt = useFmt()
  const { t } = useI18n()
  const session = shallowRef<PlaybackSession | null>(null)
  const error = shallowRef<unknown>(null)
  const opening = ref(true)
  const waiting = ref(false)
  const time = ref(0)
  const buffered = ref(0)
  const paused = ref(true)
  const ended = ref(false)
  const auth = useAuth()
  /** Скорость помним, только если так просили */
  const rate = ref(auth.prefs.player.rememberSpeed ? auth.prefs.player.speed ?? 1 : 1)
  const volume = useLocalStorage('dc_volume', 1)
  const muted = ref(false)
  const audioId = ref<string | null>(null)
  const subtitleId = ref<string | null>(null)
  /** Дорожка, которую человек сделал основной для тайтла */
  const mainAudio = ref<string | null>(null)
  const audioKept = computed(() => mainAudio.value != null && mainAudio.value === audioId.value)
  const keepAudio = () => { mainAudio.value = audioId.value }
  const lead = shallowRef<Lead | null>(null)
  const durationMs = computed(() => session.value?.durationMs ?? 0)

  let hls: Hls | null = null
  /** Safari: подпись дорожки в системном меню → её id */
  let named = new Map<string, string>()
  let caps: ClientCaps | null = null
  let last: OpenOptions | null = null
  let run = 0
  let recovered = 0
  let startAt = 0
  let lastReport = 0
  /** Место в комнате: на сколько убежали вперёд, мс */
  const drift = { ms: null as number | null }
  const engine = () => (hls ? 'hls.js' : session.value?.mode === 'hls' ? 'HLS' : 'video')
  const ahead = () => Math.max(0, buffered.value - (video.value?.currentTime ?? 0) * 1000)
  const health = useHealth(video, () => ({ aheadMs: ahead(), netBps: hls ? hls.bandwidthEstimate : null, driftMs: lead.value ? drift.ms : null }))
  /** О каком сеансе устройство уже рассказало о себе и какие советы уже дали */
  let introduced = ''
  const advised = new Set<FlowTrouble>()
  /** Субтитры выбрал или выключил сам человек: найденные позже его не перебивают */
  let choseSubtitle = false

  const audio = computed(() => session.value?.version.audio.find(a => a.id === audioId.value) ?? null)
  const subtitle = computed(() => session.value?.subtitles.find(s => s.id === subtitleId.value) ?? null)

  /** Раздача может надолго замолчать: на ней новую сессию пробуем дольше, прежде чем признать ошибку */
  const tries = () => (session.value?.streaming ? 5 : 2)

  function detach() {
    hls?.destroy()
    hls = null
    const v = video.value
    named = new Map()
    v?.querySelectorAll('track').forEach(t => t.remove())
    if (v?.src) { v.removeAttribute('src'); v.load() }
  }

  /** Озвучка внутри HLS меняется без перезапуска видео */
  function applyAudio(): boolean {
    const id = audioId.value
    if (!id) return true
    if (hls) {
      const i = hls.audioTracks.findIndex(t => t.name === id)
      if (i < 0) return !hls.audioTracks.length && !!session.value && session.value.version.audio.length < 2
      if (hls.audioTrack !== i) hls.audioTrack = i
      return true
    }
    const native = (video.value as AppleVideo | null)?.audioTracks
    if (session.value?.mode === 'hls' && native?.length) {
      const list = Array.from(native)
      if (!list.some(t => named.get(`a:${t.label}`) === id)) return false
      for (const t of list) t.enabled = named.get(`a:${t.label}`) === id
      return true
    }
    return false
  }

  // ─── Системный плеер Safari: картинка в картинке, AirPlay ───
  // Наш слой субтитров там не виден, поэтому показываем дорожку самого видео
  let system = false
  function syncSystem() {
    const v = video.value as AppleVideo | null
    if (!v || !nativeHls()) return
    const on = !!v.webkitDisplayingFullscreen || v.webkitPresentationMode === 'picture-in-picture' || !!v.webkitCurrentPlaybackTargetIsWireless
    const texts = Array.from(v.textTracks)
    if (system && !on) {
      // Дорожки могли сменить в системном меню
      const shown = texts.find(t => t.mode === 'showing')
      const sound = Array.from(v.audioTracks ?? []).find(t => t.enabled)
      const nextSub = shown ? named.get(`s:${shown.label}`) ?? null : null
      const nextAudio = sound && named.get(`a:${sound.label}`)
      if (!session.value?.burnedSubtitleId && (nextSub !== subtitleId.value || (nextAudio && nextAudio !== audioId.value))) {
        subtitleId.value = nextSub
        if (nextAudio && nextAudio !== audioId.value) { audioId.value = nextAudio; lead.value?.audio(nextAudio) }
        report()
      }
    }
    system = on
    // Выключенную однажды дорожку Safari больше не наполняет репликами, поэтому бывшую в деле только прячем
    for (const t of texts) {
      if (on && named.get(`s:${t.label}`) === subtitleId.value) t.mode = 'showing'
      else if (t.mode === 'showing') t.mode = 'hidden'
    }
  }

  /** Safari играет плейлист сам: узнаём, какая подпись какой дорожке принадлежит */
  async function nativeSource(s: PlaybackSession): Promise<string> {
    if (s.mode === 'direct') {
      for (const t of s.subtitles) {
        if (!t.vttUrl || t.partMs) continue
        const label = [t.langName, t.title].filter(Boolean).join(' · ')
        const own = named.has(`s:${label}`) ? `${label} ${named.size + 1}` : label
        named.set(`s:${own}`, t.id)
        const el = Object.assign(document.createElement('track'), { kind: 'subtitles', label: own, srclang: t.lang ?? '', src: t.vttUrl })
        video.value?.append(el)
      }
      return s.url
    }
    const own = run
    const url = `${s.url}?native=1`
    const res = await fetch(url)
    if (!res.ok) throw new ApiFailure(res.status, 'media', '')
    const text = await res.text()
    if (own !== run) return url
    for (const [, type, name, id] of text.matchAll(/TYPE=(AUDIO|SUBTITLES),.*?NAME="([^"]*)".*?URI="([^/"]+)\//g)) named.set(`${type === 'AUDIO' ? 'a' : 's'}:${name}`, id!)
    return url
  }

  async function attach(s: PlaybackSession, at: number, autoplay: boolean, own: number) {
    const v = video.value as AppleVideo | null
    if (!v) return
    startAt = at
    v.volume = volume.value
    v.defaultPlaybackRate = rate.value
    // В комнате запускает она: когда готовы все
    const play = () => { if (autoplay && !lead.value) v.play().catch(() => { paused.value = true }) }
    if (s.mode === 'hls' && !nativeHls()) {
      const { default: HlsLib } = await import('hls.js')
      if (own !== run) return
      if (!HlsLib.isSupported()) throw new ApiFailure(-1, 'unsupported', '')
      hls = new HlsLib({ startPosition: at / 1000, backBufferLength: 60, maxBufferLength: 40, maxMaxBufferLength: 90, enableWorker: true, ...(s.streaming ? { manifestLoadPolicy: PATIENT, playlistLoadPolicy: PATIENT, fragLoadPolicy: PATIENT } : { fragLoadPolicy: LOAD }) })
      hls.on(HlsLib.Events.AUDIO_TRACKS_UPDATED, applyAudio)
      hls.on(HlsLib.Events.ERROR, (_, d) => {
        if (own === run) health.fail(`${d.fatal ? 'fatal ' : ''}${d.details}${d.response?.code ? ` ${d.response.code}` : ''}`)
        if (!d.fatal || own !== run) return
        if (d.type === HlsLib.ErrorTypes.MEDIA_ERROR && recovered < 2) { recovered++; hls?.recoverMediaError(); return }
        // Сервер перезапустился или ноутбук проспал сессию: открываем новую с того же места
        if (recovered < tries() && navigator.onLine) { revive(); return }
        fail(new ApiFailure(-1, d.details, ''))
      })
      hls.loadSource(s.url)
      hls.attachMedia(v)
      hls.once(HlsLib.Events.MANIFEST_PARSED, play)
    }
    else {
      const src = nativeHls() ? await nativeSource(s) : s.url
      if (own !== run) return
      v.src = src
      v.addEventListener('loadedmetadata', () => { if (at > 0) v.currentTime = at / 1000; applyAudio(); syncSystem(); play() }, { once: true })
      // Список озвучек Safari собирает уже после метаданных
      if (v.audioTracks) v.audioTracks.onaddtrack = () => { if (own === run) applyAudio() }
    }
    v.playbackRate = rate.value
  }

  function fail(e: unknown) { error.value = e; opening.value = false; waiting.value = false; detach() }

  /** Медленной раздаче даём время: скачанное не пропадает, и следующий запрос продолжает с того же места.
   *  Не ответил никто — пробуем меньше: ждать нечего */
  async function create(body: PlaybackRequest, own: number): Promise<PlaybackSession> {
    for (let n = 1; ; n++) {
      try { return await api.post<PlaybackSession>('/playback', body) }
      catch (e) {
        const slow = e instanceof ApiFailure && e.code === 'torrent_slow'
        if (!slow || own !== run || n >= (e.more?.peers ? 8 : 3)) throw e
      }
    }
  }
  async function open(o: OpenOptions) {
    const own = ++run
    const old = session.value
    last = o
    opening.value = true
    error.value = null
    ended.value = false
    if (old) stop()
    detach()
    caps ??= detectCaps()
    const { at, paused: keepPaused, ...ask } = o
    const body: PlaybackRequest = { ...ask, caps }
    try {
      const s = await create(body, own)
      if (own !== run) { api.post(`/playback/${s.id}/stop`, { positionMs: at ?? s.positionMs }).catch(() => {}); return }
      const pos = at ?? s.positionMs
      session.value = s
      audioId.value = s.selection.audioTrackId ?? s.version.audio[0]?.id ?? null
      subtitleId.value = s.selection.subtitleTrackId ?? null
      if (s.audioKept) keepAudio()
      time.value = pos
      buffered.value = pos
      await attach(s, pos, !keepPaused, own)
      lastReport = Date.now()
    }
    catch (e) { if (own === run) fail(e) }
    if (own === run) opening.value = false
  }

  /** Заново с того же места: другое качество, версия, графические субтитры, сдвиг озвучки */
  function reopen(patch: Partial<OpenOptions> = {}) {
    if (!last) return
    const s = session.value
    return open({ ...last, versionId: s?.version.id ?? last.versionId, quality: s?.quality, audioTrackId: audioId.value, subtitleTrackId: subtitleId.value, at: time.value || startAt, paused: paused.value && !error.value && !!s, ...patch })
  }
  function retry() { recovered = 0; return session.value ? reopen({ paused: false }) : last && open(last) }

  /** `quiet` — выбрал не этот человек: остальным не повторяем */
  function pickAudio(a: AudioTrack, quiet = false) {
    audioId.value = a.id
    if (!quiet) { keepAudio(); lead.value?.audio(a.id) }
    if (!applyAudio()) reopen({ audioTrackId: a.id })
    else report()
  }
  function pickSubtitle(s: SubtitleTrack | null) {
    const burned = session.value?.burnedSubtitleId
    subtitleId.value = s?.id ?? null
    choseSubtitle = true
    if (system) syncSystem()
    if (s?.format === 'bitmap' || (burned && burned !== s?.id)) reopen({ subtitleTrackId: s?.id ?? null })
    else report()
  }

  // ─── Сдвиг субтитров: виден сразу, сохраняется, когда перестали нажимать ───
  const shifts = reactive<Record<string, number>>({})
  let saving: ReturnType<typeof setTimeout> | undefined
  const subtitleOffset = computed({
    get: () => (subtitle.value ? shifts[subtitle.value.id] ?? subtitle.value.offsetMs ?? 0 : 0),
    set: (ms: number) => {
      const s = session.value
      const track = subtitle.value
      if (!s || !track) return
      shifts[track.id] = ms
      clearTimeout(saving)
      saving = setTimeout(() => api.put(`/versions/${s.version.id}/subtitle-offset`, { trackId: track.id, ms }).catch(e => ui.toast(fmt.error(e))), 700)
    },
  })

  // ─── Управление ───
  const play = () => { if (lead.value) lead.value.play(); else video.value?.play().catch(() => {}) }
  const pause = () => { if (lead.value) lead.value.pause(); else video.value?.pause() }
  const toggle = () => (video.value?.paused ? play() : pause())
  function seek(ms: number) {
    const to = clamp(ms, 0, Math.max(0, durationMs.value - 500))
    if (lead.value) lead.value.seek(to)
    else place(to)
  }
  /** Перемотать само видео, мимо комнаты */
  function place(ms: number) {
    const v = video.value
    if (!v || !session.value) return
    const to = clamp(ms, 0, Math.max(0, durationMs.value - 500))
    time.value = to
    ended.value = false
    v.currentTime = to / 1000
    lastReport = Math.min(lastReport, Date.now() - REPORT_MS + 1500)
  }
  function setRate(r: number) {
    if (lead.value) { lead.value.rate(r); return }
    if (auth.prefs.player.rememberSpeed) auth.saveSettings({ player: { speed: r } }).catch(() => {})
    pace(r)
  }
  /** Скорость без выбора человека: её задала комната, запоминать нечего */
  function pace(r: number) { rate.value = r; if (video.value) video.value.playbackRate = r }
  /** На кадр: только на паузе, иначе не разглядеть */
  function frame(by: 1 | -1) {
    const v = video.value
    if (!v || !session.value || lead.value) return
    if (!v.paused) { v.pause(); return }
    v.currentTime = clamp(v.currentTime + by / (session.value.version.video?.fps || 24), 0, durationMs.value / 1000)
    time.value = v.currentTime * 1000
  }
  /** Для «Статистики»: что знает сам браузер */
  function stats() {
    const v = video.value
    if (!v) return null
    const q = v.getVideoPlaybackQuality?.()
    return { width: v.videoWidth, height: v.videoHeight, boxW: v.clientWidth, boxH: v.clientHeight, dropped: q?.droppedVideoFrames ?? null, frames: q?.totalVideoFrames ?? null, shown: health.shown(), aheadMs: ahead(), bps: hls ? hls.bandwidthEstimate : null, engine: engine() }
  }
  function setVolume(v: number) {
    volume.value = clamp(Math.round(v * 100) / 100, 0, 1)
    if (!video.value) return
    video.value.volume = volume.value
    video.value.muted = volume.value === 0
  }
  function toggleMute() {
    const v = video.value
    if (!v) return
    if (v.muted && volume.value === 0) setVolume(0.5)
    v.muted = !v.muted
  }

  /** Рывки продолжаются: подсказываем, что с ними делать. Один раз и только то, что человеку по силам */
  function advise(why: FlowTrouble) {
    if (advised.has(why) || !['screen', 'decode', 'net', 'source'].includes(why)) return
    advised.add(why)
    ui.toast(t(`player.slow.${why}`), { long: true })
  }

  // ─── Отчёт о месте ───
  const state = () => (ended.value ? 'ended' : paused.value ? 'paused' : 'playing')
  async function report(): Promise<void> { if (await tell() === 'gone' && !paused.value && recovered < 2) { recovered++; reopen() } }
  /** gone — сервер забыл сеанс, можно открыть новый; shut — просмотр закрыли, открывать нельзя */
  async function tell(): Promise<'ok' | 'gone' | 'shut'> {
    const s = session.value
    if (!s) return 'shut'
    lastReport = Date.now()
    const first = introduced !== s.id
    introduced = s.id
    const v = s.version
    try {
      const about = first ? await aboutDevice(engine(), { codec: v.codec, width: v.width, height: v.height, bitrate: v.durationMs ? v.sizeBytes * 8000 / v.durationMs : null, fps: v.video?.fps }) : undefined
      const said = await api.post<{ message?: string | null, trouble?: FlowTrouble | null, subtitles?: SubtitleTrack[] } | undefined>(`/playback/${s.id}/progress`, { positionMs: Math.round(time.value), state: state(), audioTrackId: audioId.value, subtitleTrackId: subtitleId.value, health: health.take(), about })
      if (said?.subtitles) joined(s, said.subtitles)
      if (said?.message) ui.toast(said.message, { long: true })
      else if (said?.trouble) advise(said.trouble)
    }
    catch (e) {
      if (session.value !== s || !(e instanceof ApiFailure)) return 'ok'
      if (e.status === 404) return 'gone'
      // Остановил администратор, вход закрыт или срок вышел: причину называет сервер
      if (e.status === 410 || e.status === 403) { run++; session.value = null; fail(e); return 'shut' }
    }
    return 'ok'
  }
  /** Сервер нашёл субтитры, пока человек смотрел. Включаются сами, если он ничего не выбирал */
  function joined(s: NonNullable<typeof session.value>, found: SubtitleTrack[]) {
    const fresh = found.filter(x => !s.subtitles.some(y => y.id === x.id))
    if (session.value !== s || !fresh.length) return
    s.subtitles = [...s.subtitles, ...fresh]
    triggerRef(session)
    if (!subtitleId.value && !choseSubtitle) subtitleId.value = fresh[0]!.id
    ui.toast(t('player.foundSubs', { name: fmt.subShort(fresh[0]!) }))
  }
  /** Поток прервался. Сначала спросим сервер, не закрыл ли он просмотр: иначе новая сессия отменила бы остановку */
  async function revive() {
    recovered++
    const own = run
    if (await tell() !== 'shut' && own === run) reopen()
  }
  function stop() {
    const s = session.value
    if (s) api.beacon(`/playback/${s.id}/stop`, { positionMs: Math.round(time.value), health: health.take() })
    session.value = null
  }

  useEventListener(video, 'timeupdate', () => {
    const v = video.value!
    if (v.seeking || !session.value || opening.value) return
    time.value = v.currentTime * 1000
    if (!v.paused && Date.now() - lastReport >= REPORT_MS) report()
  })
  useEventListener(video, 'progress', () => {
    const b = video.value!.buffered
    const now = video.value!.currentTime
    for (let i = 0; i < b.length; i++) if (b.start(i) <= now + 0.5 && b.end(i) >= now) buffered.value = b.end(i) * 1000
  })
  useEventListener(video, ['play', 'playing'], () => { paused.value = false; ended.value = false; if (video.value!.readyState > 2) { waiting.value = false; recovered = 0 } })
  useEventListener(video, 'pause', () => { paused.value = true; if (!opening.value && !video.value!.ended) report() })
  useEventListener(video, 'waiting', () => { waiting.value = true })
  // На паузе браузер о нехватке данных не сообщает: перемотали мимо буфера — ждём
  useEventListener(video, 'seeking', () => {
    const v = video.value!
    const b = v.buffered
    waiting.value = !Array.from({ length: b.length }, (_, i) => b.start(i) <= v.currentTime + 0.1 && b.end(i) > v.currentTime).some(Boolean)
  })
  useEventListener(video, ['canplay', 'seeked'], () => { waiting.value = false })
  useEventListener(video, ['webkitbeginfullscreen', 'webkitendfullscreen', 'webkitpresentationmodechanged', 'webkitcurrentplaybacktargetiswirelesschanged'] as unknown as 'play'[], syncSystem)
  useEventListener(video, 'volumechange', () => { muted.value = video.value!.muted || video.value!.volume === 0 })
  useEventListener(video, 'ended', () => { ended.value = true; paused.value = true; time.value = durationMs.value; report() })
  useEventListener(video, 'error', () => {
    if (hls || !session.value || !video.value?.getAttribute('src')) return
    if (recovered < tries() - 1) revive()
    else fail(new ApiFailure(-1, 'media', ''))
  })
  useEventListener(document, 'visibilitychange', () => { if (document.hidden && !paused.value) report() })
  useEventListener(window, 'pagehide', () => { const s = session.value; if (s) api.beacon(`/playback/${s.id}/stop`, { positionMs: Math.round(time.value), health: health.take() }) })
  // Вернулись «назад» из кеша браузера — сессия уже закрыта
  useEventListener(window, 'pageshow', (e: PageTransitionEvent) => { if (e.persisted && session.value) reopen({ paused: true }) })
  onBeforeUnmount(() => { run++; stop(); detach() })

  return { session, error, opening, waiting, time, buffered, paused, ended, rate, volume, muted, durationMs, audio, subtitle, audioId, audioKept, keepAudio, subtitleId, subtitleOffset, lead, drift, place, pace, open, reopen, retry, play, pause, toggle, seek, setRate, setVolume, toggleMute, frame, stats, pickAudio, pickSubtitle, report }
}
export type Player = ReturnType<typeof usePlayer>

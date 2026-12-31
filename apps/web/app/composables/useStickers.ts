import type { Sticker } from '~/api/types'
import { api } from '~/api/client'
import type { Together } from './useTogether'
import type { Gif } from '~/utils/gifs'

/** Что держим в руке и чем вообще можно кидаться. Один на плеер */
export function useStickers(together: Together) {
  const { t } = useI18n()
  const { busy, act } = useAct()
  const ui = useUi()
  const open = ref(false)
  const armed = shallowRef<Sticker | null>(null)
  const gifs = useGifs(open)
  const sizes = reactive({ picture: STICKER_SIZES.start, clip: CLIP_SIZE })
  const held = computed(() => (armed.value?.clipUrl ? 'clip' : 'picture'))
  const size = computed(() => sizes[held.value])
  /** Свои и друзей, со звуком впереди */
  const own = shallowRef<Sticker[]>([])
  /** Готовые звуки: их кладут и на другие картинки */
  const voices = computed(() => own.value.filter(s => s.soundUrl))
  const drawn = (id: string, name: string, imageUrl: string | null): Sticker => ({ id, name, imageUrl, width: 1, height: 1, mine: false })
  const props = computed(() => PROPS.map(id => drawn(id, t(`stick.names.${id}`), `/stickers/${id}.png`)))
  const emoji = EMOJI.map(e => drawn(e, e, null))

  const load = () => api.get<Sticker[]>('/stickers').then((l) => { own.value = l }, () => { /* встроенные есть и без сервера */ })
  watch(open, (o) => { if (o) load(); else armed.value = null })
  watch(() => together.room.value?.id, (id) => { if (!id) open.value = false })
  const grow = (by: number) => { sizes[held.value] = Math.min(STICKER_SIZES.max, Math.max(STICKER_SIZES.min, size.value * by)) }
  /** Куда прилетит: место последнего показа, пока человек не повёл пальцем или мышью */
  const place = shallowRef({ x: 0.5, y: 0.42 })
  /** null — человек не поворачивал: тогда мем чуть наклонится сам */
  const turn = ref<number | null>(null)
  /** Только что бросили: предпросмотр не закрывает прилетевшее, пока его снова не тронут */
  const sent = ref(false)
  watch([place, turn, armed, size], () => { sent.value = false }, { flush: 'sync' })
  const rotate = (by: number) => { turn.value = turned((turn.value ?? 0) + by) }
  function arm(s: Sticker | null) {
    if (s?.id !== armed.value?.id) turn.value = null
    armed.value = s
  }
  function hurl() {
    const s = armed.value
    if (!s) return
    const at = { ...place.value, size: size.value, ...(turn.value != null && { angle: Math.round(turn.value) }) }
    if (!isGif(s)) { together.hurl({ type: 'sticker', sticker: s.id }, at); sent.value = true; return }
    if (together.hurl({ type: 'gif', gif: { url: s.id, name: s.name, width: s.width, height: s.height, clip: s.clipUrl ?? undefined, voice: s.voice } }, at)) gifs.shared(s)
    sent.value = true
  }
  /** Что можно озвучить: свою картинку, встроенный рисунок (станет своим мемом) и гифку. У видео звук уже есть */
  const canVoice = (s: Sticker) => !s.clipUrl && (s.mine || isGif(s) || isProp(s))
  const isProp = (s: Sticker) => (PROPS as readonly string[]).includes(s.id)

  /** Новый — вперёд, прежний — на своё место; и сразу в руку */
  function put(s: Sticker) {
    own.value = own.value.some(x => x.id === s.id) ? own.value.map(x => (x.id === s.id ? s : x)) : [s, ...own.value]
    if (open.value) arm(s)
  }
  const bare = (f: File) => f.name.replace(/\.[^.]+$/, '').slice(0, 40)
  const send = (f: File, q: { name: string, from?: number }) => act(async () => { put(await api.upload<Sticker>('/stickers', f, q, f.type || undefined)); voicing.value = null })
  /** Что заполняем: звук (`to` — чей; `file` нет — меняем только значок) или своё видео (`film` — его длина). `sound` нет — браузер звук не разобрал */
  const voicing = shallowRef<{ to: Sticker | null, file: File | null, sound: AudioBuffer | null, film?: number } | null>(null)
  // Чего не разобрал браузер, то ещё может разобрать сервер
  const decode = (f: File) => f.arrayBuffer().then(b => new OfflineAudioContext(1, 1, 44100).decodeAudioData(b)).catch(() => null)
  async function add(f: File) {
    if (!isFilm(f)) { await send(f, { name: bare(f) }); return }
    if (f.size > CLIP_BYTES) { ui.toast(t('stick.big')); return }
    busy.value = true
    const film = await filmLength(f)
    const long = film > CLIP_SECS + 0.2
    const sound = long ? await decode(f) : null
    busy.value = false
    if (!long) await send(f, { name: bare(f) })
    else if (open.value) voicing.value = { to: null, file: f, sound, film }
  }
  async function voice(f: File, to: Sticker) {
    if (f.size > SOUND_BYTES) { ui.toast(t('stick.heavy')); return }
    busy.value = true
    const sound = await decode(f)
    busy.value = false
    if (open.value && armed.value?.id === to.id) voicing.value = { to, file: f, sound }
  }
  async function save(o: { from: number, name: string, icon: string, color: string }) {
    const v = voicing.value
    if (!v) return
    const from = Math.round(o.from * 1000)
    const { name, icon, color } = o
    if (!v.to) { if (v.file) await send(v.file, { name, from }); return }
    const { to, file } = v
    await act(async () => {
      put(file ? await api.upload<Sticker>(`/stickers/${to.id}/sound`, file, { from, name, icon, color }, file.type || undefined) : await api.patch<Sticker>(`/stickers/${to.id}`, { icon, color }))
      voicing.value = null
    })
  }
  /** Готовый звук — на картинку. Гифка чужая и у нас не хранится: звук летит вместе с ней, а в библиотеку она не попадает */
  async function borrow(s: Sticker, from: Sticker) {
    if (isGif(s)) { arm({ ...s, voice: from.id, soundUrl: from.soundUrl, soundIcon: from.soundIcon, soundColor: from.soundColor } as Gif); return }
    await act(async () => put(await api.post<Sticker>(`/stickers/${s.id}/sound`, {}, { like: from.id, name: s.name })))
  }
  watch(armed, (a) => { if (voicing.value?.to && a?.id !== voicing.value.to.id) voicing.value = null })
  watch(open, () => { voicing.value = null })
  async function mute(s: Sticker) {
    if (isGif(s)) { arm({ ...s, voice: undefined, soundUrl: null, soundIcon: null, soundColor: null } as Gif); return }
    await act(async () => put(await api.del<Sticker>(`/stickers/${s.id}/sound`)))
  }
  const drop = (s: Sticker) => act(async () => { await api.del(`/stickers/${s.id}`); own.value = own.value.filter(x => x.id !== s.id); armed.value = null }, t('stick.removed'))
  return { open, armed, gifs, size, place, turn, sent, rotate, own, voices, props, emoji, busy, grow, arm, hurl, canVoice, add, voicing, voice, save, borrow, mute, drop }
}
export type Stickers = ReturnType<typeof useStickers>

/** У файла с телефона вид бывает не указан */
export const isFilm = (f: File) => f.type.startsWith('video/') || /\.(?:mp4|mov|webm|m4v)$/i.test(f.name)
/** Длина видео в секундах; не открылось — ноль, и решит сервер */
export function filmLength(f: File): Promise<number> {
  const v = document.createElement('video')
  const url = URL.createObjectURL(f)
  return new Promise<number>((ok) => {
    v.preload = 'metadata'
    v.onloadedmetadata = () => ok(Number.isFinite(v.duration) ? v.duration : 0)
    v.onerror = () => ok(0)
    setTimeout(ok, 8000, 0)
    v.src = url
  }).finally(() => URL.revokeObjectURL(url))
}

/** Звук броска: свой у мема, иначе короткий шлепок. Через Web Audio: Safari не даёт сайту просто взять и заиграть */
export function useStickerSound(volume: () => number) {
  const on = useSettings().part('together', 'stickerSound')
  let ctx: AudioContext | null = null
  const ready = new Map<string, Promise<AudioBuffer>>()
  const wake = () => { ctx ??= new AudioContext(); if (ctx.state === 'suspended') ctx.resume().catch(() => {}) }
  useEventListener(window, ['pointerdown', 'keydown'], wake, { capture: true, passive: true })
  onScopeDispose(() => { ctx?.close().catch(() => {}) })
  function out(c: AudioContext, gain: number) { const g = c.createGain(); g.gain.value = gain * volume(); g.connect(c.destination); return g }
  function slap(c: AudioContext) {
    const b = c.createBuffer(1, c.sampleRate * 0.12, c.sampleRate)
    const d = b.getChannelData(0)
    for (let i = 0; i < d.length; i++) d[i] = (Math.random() * 2 - 1) * Math.exp(-i / (c.sampleRate * 0.016))
    const src = new AudioBufferSourceNode(c, { buffer: b })
    src.connect(new BiquadFilterNode(c, { type: 'lowpass', frequency: 1700 })).connect(out(c, 0.5))
    src.start()
  }
  return {
    on,
    async play(url?: string | null) {
      const c = ctx
      if (!c || !on.value || !volume()) return
      if (!url) { slap(c); return }
      try {
        if (!ready.has(url)) ready.set(url, fetch(url, { credentials: 'same-origin' }).then(r => r.arrayBuffer()).then(b => c.decodeAudioData(b)))
        const src = new AudioBufferSourceNode(c, { buffer: await ready.get(url)! })
        src.connect(out(c, 0.8))
        src.start()
      }
      catch { ready.delete(url); slap(c) }
    },
  }
}

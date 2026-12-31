import type { Sticker } from '~/api/types'
import { api } from '~/api/client'
import type { Together } from './useTogether'

/** Что держим в руке и чем вообще можно кидаться. Один на плеер */
export function useStickers(together: Together) {
  const { t } = useI18n()
  const { busy, act } = useAct()
  const ui = useUi()
  const open = ref(false)
  const armed = shallowRef<Sticker | null>(null)
  const gifs = useGifs(open)
  const size = ref(STICKER_SIZES.start)
  const own = shallowRef<Sticker[]>([])
  const drawn = (id: string, name: string, imageUrl: string | null): Sticker => ({ id, name, imageUrl, width: 1, height: 1, mine: false })
  const props = computed(() => PROPS.map(id => drawn(id, t(`stick.names.${id}`), `/stickers/${id}.png`)))
  const emoji = EMOJI.map(e => drawn(e, e, null))

  const load = () => api.get<Sticker[]>('/stickers').then((l) => { own.value = l }, () => { /* встроенные есть и без сервера */ })
  watch(open, (o) => { if (o) load(); else armed.value = null })
  watch(() => together.room.value?.id, (id) => { if (!id) open.value = false })
  const grow = (by: number) => { size.value = Math.min(STICKER_SIZES.max, Math.max(STICKER_SIZES.min, size.value * by)) }
  /** Ещё раз тот же — положить обратно */
  const pick = (s: Sticker) => { armed.value = armed.value?.id === s.id ? null : s }
  function hurl(x: number, y: number) {
    const s = armed.value
    if (!s) return
    if (!isGif(s)) { together.hurl({ type: 'sticker', sticker: s.id }, x, y, size.value); return }
    if (together.hurl({ type: 'gif', gif: { url: s.id, name: s.name, width: s.width, height: s.height } }, x, y, size.value)) gifs.shared(s)
  }

  const add = (f: File) => act(async () => {
    const s = await api.upload<Sticker>('/stickers', f, { name: f.name.replace(/\.[^.]+$/, '') }, f.type || undefined)
    own.value = [s, ...own.value]
    armed.value = s
  })
  const changed = (s: Sticker) => { own.value = own.value.map(x => (x.id === s.id ? s : x)); if (armed.value?.id === s.id) armed.value = s }
  /** Звук длиннее нужного: ждём, пока человек выберет место */
  const cutting = shallowRef<{ s: Sticker, file: File, sound: AudioBuffer } | null>(null)
  const voice = (s: Sticker, f: File, from = 0) => act(async () => {
    changed(await api.upload<Sticker>(`/stickers/${s.id}/sound`, f, { from: Math.round(from * 1000) }, f.type || undefined))
    cutting.value = null
  })
  async function sounds(s: Sticker, f: File) {
    if (f.size > SOUND_BYTES) { ui.toast(t('stick.heavy')); return }
    busy.value = true
    // Чего не разобрал браузер, то ещё может разобрать сервер
    const sound = await f.arrayBuffer().then(b => new OfflineAudioContext(1, 1, 44100).decodeAudioData(b)).catch(() => null)
    busy.value = false
    if (armed.value?.id !== s.id) return
    if (sound && sound.duration > SOUND_SECS + 0.2) cutting.value = { s, file: f, sound }
    else await voice(s, f)
  }
  watch(armed, (a) => { if (a?.id !== cutting.value?.s.id) cutting.value = null })
  const mute = (s: Sticker) => act(async () => changed(await api.del<Sticker>(`/stickers/${s.id}/sound`)))
  const drop = (s: Sticker) => act(async () => { await api.del(`/stickers/${s.id}`); own.value = own.value.filter(x => x.id !== s.id); armed.value = null }, t('stick.removed'))
  return { open, armed, gifs, size, own, props, emoji, busy, grow, pick, hurl, add, cutting, voice, sounds, mute, drop }
}
export type Stickers = ReturnType<typeof useStickers>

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

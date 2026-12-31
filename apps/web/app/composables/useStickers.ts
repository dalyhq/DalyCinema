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
  const sizes = reactive({ picture: STICKER_SIZES.start, sound: SOUND_SIZE, clip: CLIP_SIZE })
  const held = computed(() => (armed.value?.bare ? 'sound' : armed.value?.clipUrl ? 'clip' : 'picture'))
  const size = computed(() => sizes[held.value])
  /** Мемы и звуки, свои и друзей: лежат вместе */
  const all = shallowRef<Sticker[]>([])
  const own = computed(() => all.value.filter(s => !s.bare))
  const sounds = computed(() => all.value.filter(s => s.bare))
  const drawn = (id: string, name: string, imageUrl: string | null): Sticker => ({ id, name, imageUrl, width: 1, height: 1, mine: false })
  const props = computed(() => PROPS.map(id => drawn(id, t(`stick.names.${id}`), `/stickers/${id}.png`)))
  const emoji = EMOJI.map(e => drawn(e, e, null))

  const load = () => api.get<Sticker[]>('/stickers').then((l) => { all.value = l }, () => { /* встроенные есть и без сервера */ })
  watch(open, (o) => { if (o) load(); else armed.value = null })
  watch(() => together.room.value?.id, (id) => { if (!id) open.value = false })
  const grow = (by: number) => { sizes[held.value] = Math.min(STICKER_SIZES.max, Math.max(STICKER_SIZES.min, size.value * by)) }
  /** Ещё раз тот же — положить обратно */
  const pick = (s: Sticker) => { armed.value = armed.value?.id === s.id ? null : s }
  function hurl(x: number, y: number) {
    const s = armed.value
    if (!s) return
    if (!isGif(s)) { together.hurl({ type: 'sticker', sticker: s.id }, x, y, size.value); return }
    if (together.hurl({ type: 'gif', gif: { url: s.id, name: s.name, width: s.width, height: s.height, clip: s.clipUrl ?? undefined } }, x, y, size.value)) gifs.shared(s)
  }

  const add = (f: File) => act(async () => {
    const s = await api.upload<Sticker>('/stickers', f, { name: f.name.replace(/\.[^.]+$/, '') }, f.type || undefined)
    all.value = [s, ...all.value]
    armed.value = s
  })
  const changed = (s: Sticker) => { all.value = all.value.map(x => (x.id === s.id ? s : x)); if (armed.value?.id === s.id) armed.value = s }
  /** Что заполняем: `to` — чей звук, null — сам по себе; `file` нет — меняем только значок; `sound` нет — браузер файл не разобрал */
  const voicing = shallowRef<{ to: Sticker | null, file: File | null, sound: AudioBuffer | null } | null>(null)
  async function voice(f: File, to: Sticker | null) {
    if (f.size > SOUND_BYTES) { ui.toast(t('stick.heavy')); return }
    busy.value = true
    // Чего не разобрал браузер, то ещё может разобрать сервер
    const sound = await f.arrayBuffer().then(b => new OfflineAudioContext(1, 1, 44100).decodeAudioData(b)).catch(() => null)
    busy.value = false
    if (open.value && (!to || armed.value?.id === to.id)) voicing.value = { to, file: f, sound }
  }
  const save = (o: { from: number, name: string, icon: string, color: string }) => act(async () => {
    const v = voicing.value
    if (!v) return
    const { name, icon, color } = o
    if (v.file && v.to) changed(await api.upload<Sticker>(`/stickers/${v.to.id}/sound`, v.file, { from: Math.round(o.from * 1000), icon, color }, v.file.type || undefined))
    else if (v.file) {
      const s = await api.upload<Sticker>('/sounds', v.file, { from: Math.round(o.from * 1000), name, icon, color }, v.file.type || undefined)
      all.value = [s, ...all.value]
      armed.value = s
    }
    else if (v.to) changed(await api.patch<Sticker>(`/stickers/${v.to.id}`, { name, icon, color }))
    voicing.value = null
  })
  /** Готовый звук — на свой мем */
  const borrow = (s: Sticker, from: Sticker) => act(async () => changed(await api.post<Sticker>(`/stickers/${s.id}/sound`, {}, { like: from.id })))
  watch(armed, (a) => { if (voicing.value?.to && a?.id !== voicing.value.to.id) voicing.value = null })
  watch(open, () => { voicing.value = null })
  const mute = (s: Sticker) => act(async () => changed(await api.del<Sticker>(`/stickers/${s.id}/sound`)))
  const drop = (s: Sticker) => act(async () => { await api.del(`/stickers/${s.id}`); all.value = all.value.filter(x => x.id !== s.id); armed.value = null }, t(s.bare ? 'stick.gone' : 'stick.removed'))
  return { open, armed, gifs, size, own, sounds, props, emoji, busy, grow, pick, hurl, add, voicing, voice, save, borrow, mute, drop }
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

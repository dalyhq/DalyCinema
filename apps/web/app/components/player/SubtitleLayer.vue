<script setup lang="ts">
import type JASSUB from 'jassub'
import type { PlaybackSession } from '~/api/types'
type Sub = PlaybackSession['subtitles'][number]
const props = defineProps<{ video: HTMLVideoElement | null, sub: Sub | null, fonts: string[], time: number, /** плюс — позже звука */ offset: number, duration: number }>()
const cues = shallowRef<Cue[]>([])
let ass: JASSUB | null = null
let feed: ReturnType<typeof partFeed> | null = null
let run = 0
/** Место в самих субтитрах */
const at = computed(() => props.time - props.offset)
function drop() { feed?.stop(); feed = null; cues.value = []; ass?.destroy().catch(() => {}); ass = null }

async function load(url: string, signal?: AbortSignal) {
  const res = await fetch(url, { signal })
  if (!res.ok) throw new Error(String(res.status))
  return res.text()
}
async function draw(video: HTMLVideoElement, source: { subUrl: string } | { subContent: string }, own: number) {
  const { default: Renderer } = await import('jassub')
  if (own !== run) return
  const abs = (u: string) => new URL(u, location.href).href
  const made = new Renderer({ video, ...('subUrl' in source ? { subUrl: abs(source.subUrl) } : source), fonts: props.fonts.map(abs), queryFonts: false, timeOffset: -props.offset / 1000 })
  ass = made
  await made.ready
}
function follow(url: string, partMs: number, add: (text: string) => void) {
  feed = partFeed({ partMs, durationMs: props.duration, load: (n, signal) => load(partUrl(url, n), signal), add })
  feed.at(at.value)
}
watch(at, ms => feed?.at(ms))
watch(() => props.offset, (ms) => { if (ass) { ass.timeOffset = -ms / 1000; ass.resize(true).catch(() => {}) } })

/** Дорожка растёт по мере загрузки файла: рисовальщик один, текст в нём обновляется */
function followAss(video: HTMLVideoElement, sub: Sub, own: number) {
  const join = assJoiner()
  let text = ''
  let made: Promise<void> | null = null
  follow(sub.assUrl!, sub.partMs!, async (chunk) => {
    text = join(chunk)
    if (!text) return
    const first = !made
    try {
      await (made ??= draw(video, { subContent: text }, own))
      if (!first && own === run) await ass?.renderer.setTrack(text)
    }
    catch (e) { if (first && own === run) plain(sub, own, e) }
  })
}
async function plain(sub: Sub, own: number, why?: unknown) {
  if (why) { console.warn('ASS не нарисовать, беру WebVTT', why); drop() }
  if (!sub.vttUrl) return
  if (sub.partMs) { follow(sub.vttUrl, sub.partMs, (text) => { cues.value = mergeCues(cues.value, parseVtt(text)) }); return }
  try {
    const text = await load(sub.vttUrl)
    if (own === run) cues.value = parseVtt(text)
  }
  catch { if (own === run) useUi().toast(useNuxtApp().$i18n.t('player.subsFailed')) }
}

watch(() => [props.sub?.id, props.sub?.vttUrl, props.sub?.assUrl, props.video] as const, async () => {
  const own = ++run
  drop()
  const { sub, video } = props
  if (!sub || !video) return
  if (!sub.assUrl || typeof OffscreenCanvas === 'undefined') return plain(sub, own)
  if (sub.partMs) return followAss(video, sub, own)
  try { await draw(video, { subUrl: sub.assUrl }, own) }
  catch (e) { if (own === run) plain(sub, own, e) }
}, { immediate: true })
onBeforeUnmount(() => { run++; drop() })

const now = computed(() => cuesAt(cues.value, at.value))
const top = computed(() => now.value.filter(c => c.top))
const bottom = computed(() => now.value.filter(c => !c.top))
</script>

<template>
  <div class="frame__subs" aria-live="off">
    <!-- parseVtt оставляет только i, b, u, остальное экранирует -->
    <!-- eslint-disable-next-line vue/no-v-html -->
    <div v-if="top.length" class="sub-line sub-line--song"><p v-for="c in top" :key="c.start + c.html" v-html="c.html" /></div>
    <!-- eslint-disable-next-line vue/no-v-html -->
    <div v-if="bottom.length" class="sub-line"><p v-for="c in bottom" :key="c.start + c.html" :style="{ textAlign: c.align }" v-html="c.html" /></div>
  </div>
</template>

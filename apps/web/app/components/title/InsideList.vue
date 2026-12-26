<script setup lang="ts">
// Что внутри раздачи: файл и все его дорожки, как они есть
import type { Inside, InsideSound, InsideText } from '~/api/types'
const props = defineProps<{ x: Inside }>()
const { t } = useI18n()
const fmt = useFmt()
const lang = (c?: string | null) => fmt.langOf({ lang: c, langName: t('release.noLang') })
const file = computed(() => {
  const { container, height, codec, hdr, bitrate, files } = props.x
  return [container, ...pictureOf({ height, hdr }), codec && codecName(codec), !!bitrate && t('fmt.mbit', { n: (bitrate / 1e6).toLocaleString(fmt.locale.value, { maximumFractionDigits: 1 }) }), files > 1 && t('n.files', files)]
})
const sound = (a: InsideSound) => [a.voice && t(`dub.${a.voice}`), a.studio ?? a.name, a.channels > 0 && channelsName(a.channels), a.codec && codecName(a.codec), a.outer && t('tracks.external')]
/** Субтитров бывает два десятка: по строке на язык */
const texts = computed(() => {
  const by = new Map<string, InsideText[]>()
  for (const s of props.x.subs) by.set(s.lang ?? '', [...(by.get(s.lang ?? '') ?? []), s])
  return [...by].map(([l, list]) => `${lang(l || null)}${list.every(s => s.forced) ? ` (${fmt.lower(t('tracks.forced'))})` : ''}`)
})
</script>

<template>
  <div class="inside">
    <p class="line__meta"><Dots :parts="file" /></p>
    <ul v-if="x.audio.length || texts.length" class="inside__list" :aria-label="$t('release.inside')"><li v-for="(a, i) in x.audio" :key="i"><b>{{ lang(a.lang) }}</b><span class="line__meta"><Dots :parts="sound(a)" /></span></li><li v-if="texts.length"><b>{{ $t('tracks.subs') }}</b><span class="line__meta">{{ fmt.lower(texts.join(', ')) }}</span></li></ul>
  </div>
</template>

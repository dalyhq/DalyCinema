<script setup lang="ts">
import type { Version } from '~/api/types'
import { api } from '~/api/client'
// «Файл и дорожки»: из чего состоит видео и чем его забрать себе
const props = defineProps<{ titleId: string, episodeId?: string | null, name: string }>()
const open = defineModel<boolean>('open', { required: true })
const fmt = useFmt()
const { t } = useI18n()
const { data, error, reload } = useLoad(async s => (open.value ? (await api.get<{ versions: Version[] }>(`/titles/${props.titleId}/versions`, { episode: props.episodeId }, s)).versions : null), [open, () => props.episodeId])
const mbit = (bps: number) => t('pstat.mbit', { n: (bps / 1e6).toLocaleString(fmt.locale.value, { maximumFractionDigits: 1 }) })
const HDR = { hdr10: 'HDR10', hlg: 'HLG', dv: 'Dolby Vision' }
const facts = (v: Version) => {
  const x = v.video
  return [
    [t('pstat.file'), [v.container.toUpperCase(), fmt.size(v.sizeBytes), fmt.runtime(v.durationMs), v.durationMs ? mbit(v.bitrate ?? v.sizeBytes * 8000 / v.durationMs) : null]],
    [t('pstat.video'), [`${v.width}×${v.height}`, codecName(v.codec), x?.profile, x?.bitDepth && t('pstat.bit', { n: x.bitDepth }), v.hdr ? HDR[v.hdr] : null, x?.fps && t('pstat.fps', { n: x.fps.toLocaleString(fmt.locale.value) })]],
    [t('file.pixels'), [x?.pixelFormat, x?.colorSpace]],
  ].map(([k, list]) => [k as string, (list as unknown[]).filter(Boolean).join(' · ')] as const).filter(([, s]) => s)
}
</script>

<template>
  <Modal v-model:open="open" wide :title="$t('file.title')">
    <p class="field__hint mb-4">{{ name }}</p>
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <div v-else-if="!data" class="grid gap-3"><div class="sk h-8 w-1/2" /><div class="sk h-24" /></div>
    <p v-else-if="!data.length" class="state__text">{{ $t('title.noFile') }}</p>
    <section v-for="v in data ?? []" :key="v.id" class="fileinfo">
      <div class="fileinfo__head"><h3 class="fileinfo__name">{{ v.label }}</h3><button v-if="v.canSave && !v.streaming" type="button" class="btn btn--ghost btn--sm" @click="saveFile(`/versions/${v.id}/download`)"><Ic n="ph:download-simple" /><span>{{ $t('file.save') }}</span></button></div>
      <dl class="fileinfo__facts"><template v-for="[k, s] in facts(v)" :key="k"><dt>{{ k }}</dt><dd>{{ s }}</dd></template><template v-if="v.path"><dt>{{ $t('file.path') }}</dt><dd class="mono">{{ v.path }}</dd></template></dl>
      <h4 v-if="v.audio.length" class="sheet__title mt-5!">{{ $t('tracks.audio') }}</h4>
      <ul v-if="v.audio.length" class="lines"><li v-for="a in v.audio" :key="a.id" class="line line--slim"><span class="line__main"><span class="line__name">{{ fmt.audioName(a) }}</span><span class="line__meta"><Dots :parts="[codecName(a.codec), channelsName(a.channels), a.external && $t('tracks.external')]" /></span></span></li></ul>
      <h4 v-if="v.subtitles.length" class="sheet__title mt-5!">{{ $t('tracks.subs') }}</h4>
      <ul v-if="v.subtitles.length" class="lines"><li v-for="s in v.subtitles" :key="s.id" class="line line--slim"><span class="line__main"><span class="line__name">{{ fmt.subName(s) }}</span><span class="line__meta"><Dots :parts="[s.format === 'bitmap' ? $t('tracks.bitmap') : s.format.toUpperCase(), s.external && $t('tracks.external')]" /></span></span><button v-if="v.canSave" type="button" class="icon-btn icon-btn--sm" :aria-label="$t('file.saveSub', { name: fmt.subName(s) })" :title="$t('file.save')" @click="saveFile(`/subtitles/${s.id}/download`)"><Ic n="ph:download-simple" /></button></li></ul>
    </section>
  </Modal>
</template>

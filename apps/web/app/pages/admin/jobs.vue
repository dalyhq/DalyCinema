<script setup lang="ts">
import type { Job, UpscaleTitle } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const { data, error, reload } = useLoad(() => api.get<{ running: Job[], queued: number, failed: Job[] }>('/admin/jobs'))
const visible = useDocumentVisibility()
const { data: made, reload: reloadMade } = useLoad(() => api.get<UpscaleTitle[]>('/admin/upscale/titles'))
useIntervalFn(() => { if (visible.value === 'visible') { reload(); reloadMade() } }, 3000)
const stop = (j: Job) => act(async () => { await api.del(`/admin/jobs/${j.id}`); await Promise.all([reload(), reloadMade()]) })
const picked = shallowRef<UpscaleTitle | null>(null)
const pickedOpen = computed({ get: () => !!picked.value, set: (o) => { if (!o) { picked.value = null; reloadMade() } } })
const { busy, act } = useAct()
const retry = (list: Job[]) => act(async () => { for (const j of list) await api.post(`/admin/jobs/${j.id}/retry`); await reload() }, t('srv.retried'))
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('admin.jobs') }}</h1></div>
    <p class="sect__lead">{{ $t('srv.jobsNote') }}</p>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <template v-else-if="data">
      <StateBlock v-if="!data.running.length && !data.failed.length && !data.queued" icon="ph:check-circle" :title="$t('admin.noJobs')" :text="$t('admin.noJobsText')"><NuxtLink class="btn btn--ghost" to="/admin/schedule">{{ $t('adm.page.schedule') }}</NuxtLink></StateBlock>
      <section v-if="data.running.length || data.queued" class="sect"><h2 class="sect__title mb-3">{{ $t('srv.now') }}</h2><div class="lines"><div v-for="j in data.running" :key="j.id" class="line"><Ic :n="j.waiting ? 'ph:pause' : 'ph:circle-notch'" class="line__ic" :class="{ spin: !j.waiting }" /><span class="line__main gap-2!"><span class="line__name" :class="{ 'whitespace-normal!': j.kind === 'upscale' }">{{ j.label }}</span><span v-if="j.waiting" class="line__meta">{{ $t('ready4k.waiting') }}</span><ProgressLine v-if="j.progress != null" :value="j.progress" /></span><span class="line__meta">{{ j.progress != null ? `${Math.round(j.progress * 100)} %` : fmt.ago(j.startedAt) }}</span><button v-if="j.kind === 'upscale'" type="button" class="btn btn--text" :disabled="busy" :aria-label="`${$t('act.cancel')}: ${j.label}`" @click="stop(j)">{{ $t('act.cancel') }}</button></div></div><p v-if="data.queued" class="field__hint mt-3">{{ $t('admin.queued', { n: data.queued }) }}</p></section>
      <section v-if="data.failed.length" class="sect"><div class="sect__row"><h2 class="sect__title">{{ $t('admin.failed') }}</h2><button v-if="data.failed.length > 1" type="button" class="btn btn--text btn--sm" :disabled="busy" @click="retry(data.failed)">{{ $t('srv.retryAll') }}</button></div><div class="lines"><div v-for="j in data.failed" :key="j.id" class="line"><span class="line__main"><span class="line__name whitespace-normal! wrap-anywhere">{{ j.label }}</span><span class="line__meta text-danger! wrap-anywhere">{{ j.error }}</span></span><button v-if="j.kind === 'upscale'" type="button" class="btn btn--text" :disabled="busy" :aria-label="`${$t('act.cancel')}: ${j.label}`" @click="stop(j)">{{ $t('act.cancel') }}</button><button type="button" class="btn btn--text" :disabled="busy" :aria-label="`${$t('act.retry')}: ${j.label}`" @click="retry([j])">{{ $t('act.retry') }}</button></div></div></section>
      <section v-if="made?.length" class="sect"><h2 class="sect__title mb-3">{{ $t('ready4k.all') }}</h2><div class="lines"><button v-for="m in made" :key="m.titleId" type="button" class="line line--btn" @click="picked = m"><span class="line__main"><span class="line__name">{{ m.title }}</span><span class="line__meta"><Dots :parts="[m.ready > 0 && $t('n.videos', m.ready), m.ready > 0 && fmt.size(m.readyBytes), m.queued > 0 && $t('ready4k.allQueued', { n: m.queued })]" /></span></span><Ic n="ph:caret-right" class="line__ic" /></button></div></section>
      <Ready4k v-if="picked" v-model:open="pickedOpen" :scope="{ titleId: picked.titleId }" :name="picked.title" @changed="reloadMade" />
    </template>
  </div>
</template>

<script setup lang="ts">
import type { Report } from '~/api/types'
import { api } from '~/api/client'
// Жалобы людей друг на друга: кто, на кого, о чём и что с этим сделать
const { t } = useI18n()
const fmt = useFmt()
const board = useAdmin()
const { busy, act } = useAct()
const all = ref(false)
const { data, error, reload } = useLoad(s => api.get<Report[]>('/admin/reports', { all: all.value || undefined }, s), [all])
const refresh = () => { board.refresh(); return reload() }
const done = (r: Report) => act(async () => { await api.post(`/admin/reports/${r.id}/resolve`); await refresh() }, t('rep.done'))
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.reports') }}</h1><div class="page__end"><button type="button" class="chip" :aria-pressed="all" @click="all = !all">{{ $t('rep.all') }}</button></div></div>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <StateBlock v-else-if="data && !data.length" icon="ph:flag" :title="$t('rep.none')" :text="$t('rep.noneText')" />
    <div v-else class="lines"><div v-for="r in data ?? []" :key="r.id" class="line rep" :class="{ 'is-done': r.resolvedAt }"><span class="avatar"><Face :name="r.about.name" :src="r.about.avatarUrl" /></span>
      <span class="line__main"><NuxtLink class="line__name" :to="`/admin/people/${r.about.id}`">{{ r.about.name }}</NuxtLink>
        <span class="line__meta whitespace-normal!"><Dots :parts="[$t(`safe.reason.${r.reason}`), $t('rep.by', { name: r.by.name }), fmt.ago(r.at), r.about.blocked && $t('rep.shut'), r.resolvedAt && $t('rep.resolved', { name: r.resolvedBy ?? '—' })]" /></span>
        <blockquote v-if="r.text" class="quote">{{ r.text }}</blockquote><span v-if="r.note" class="rep__note">{{ r.note }}</span></span>
      <button v-if="!r.resolvedAt" type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="done(r)">{{ $t('rep.do') }}</button></div></div>
  </div>
</template>

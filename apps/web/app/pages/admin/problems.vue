<script setup lang="ts">
import type { Problem, Problems } from '~/api/types'
import { api } from '~/api/client'
// Что у людей не работает. Не ушло разработчикам само — issue заводят отсюда, из текста без личного
const { t } = useI18n()
const fmt = useFmt()
const board = useAdmin()
const { busy, act } = useAct()
const all = ref(false)
const { data, error, reload } = useLoad(s => api.get<Problems>('/admin/problems', { all: all.value || undefined }, s), [all])
const refresh = () => { board.refresh(); return reload() }
const done = (p: Problem) => act(async () => { await api.post(`/admin/problems/${p.id}/resolve`); await refresh() }, t('prob.done'))
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.problems') }}</h1><div class="page__end"><button type="button" class="chip" :aria-pressed="all" @click="all = !all">{{ $t('rep.all') }}</button></div></div>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <StateBlock v-else-if="data && !data.items.length" icon="ph:bug" :title="$t('prob.none')" :text="$t('prob.noneText')" />
    <div v-else class="lines"><div v-for="p in data?.items ?? []" :key="p.id" class="line rep prob" :class="{ 'is-done': p.resolvedAt }">
      <span class="line__main"><span class="prob__text">{{ p.text }}</span>
        <span class="line__meta whitespace-normal!"><Dots :parts="[p.by.name, fmt.ago(p.at), problemWhere(p), p.sentAt ? $t('prob.sent') : p.waiting && $t('prob.waiting')]" /></span>
        <a v-if="p.shot" class="prob__shot" :href="`/api/admin/problems/${p.id}/shot`" target="_blank" rel="noopener"><img :src="`/api/admin/problems/${p.id}/shot`" :alt="$t('problem.shot')" loading="lazy"></a></span>
      <span class="line__end"><a v-if="data?.repository && !p.sentAt && !p.waiting && !p.resolvedAt" class="btn btn--text" :href="issueLink(data.repository, p)" target="_blank" rel="noopener">{{ $t('prob.issue') }}</a>
        <button v-if="!p.resolvedAt" type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="done(p)">{{ $t('rep.do') }}</button></span></div></div>
  </div>
</template>

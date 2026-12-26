<script setup lang="ts">
import type { SystemInfo } from '~/api/types'
import { api } from '~/api/client'
// Настройки одной темы; поле сверху ищет сразу по всем
definePageMeta({ validate: r => ['general', 'info', 'playback', 'downloads'].includes(String((r.params as { topic: string }).topic)) })
const { t, te } = useI18n()
const fmt = useFmt()
const route = useRoute()
const topic = String((route.params as { topic: string }).topic) as SettingTopic
const store = useServerSettings()
store.load()
const { settings } = useAdminMap()
const { data: sys, reload } = useLoad(() => api.get<SystemInfo>('/admin/system'))

/** Настройки, которых сервер не знает, не показываем */
const known = computed(() => (store.data ? settings.value.filter(s => s.kind === 'secret' || pick(store.data!, s.path) !== undefined) : []))
const blocks = computed(() => [...new Set(known.value.filter(s => s.topic === topic).map(s => s.block))].map(id => ({ id, defs: known.value.filter(s => s.topic === topic && s.block === id) })))
const q = ref('')
const found = computed(() => findIn(known.value.map((def) => {
  const id = settingId(def)
  return { def, name: t(`cfg.f.${id}.name`), more: `${te(`cfg.f.${id}.note`) ? t(`cfg.f.${id}.note`) : ''} ${t(`cfg.f.${id}.words`)} ${t(`cfg.block.${def.block}`)}` }
}), q.value, 20).map(x => x.def))

const lit = ref('')
async function show() {
  lit.value = route.hash.slice(1)
  if (!lit.value || !store.data) return
  q.value = ''
  await nextTick()
  const el = document.getElementById(lit.value)
  el?.scrollIntoView({ block: 'center' })
  el?.querySelector<HTMLElement>('input, button, textarea')?.focus({ preventScroll: true })
}
watch([() => route.hash, () => !!store.data], show)
onMounted(show)

const { busy, act } = useAct()
const freeing = ref(false)
const freeCache = () => act(async () => { await api.del('/admin/cache'); freeing.value = false; await reload() }, t('admin.cacheFreed'))
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t(`adm.page.${topic}`) }}</h1><div class="page__end admin__find"><input v-model="q" class="input input--sm" type="search" :placeholder="$t('cfg.find')" :aria-label="$t('cfg.find')"></div></div>
    <ErrorBlock v-if="store.error && !store.data" :error="store.error" @retry="store.load" />
    <template v-else-if="q.trim()">
      <p v-if="!found.length" class="sect__lead" role="status">{{ $t('adm.nothing') }}</p>
      <SettingRow v-for="d in found" :key="d.path" :def="d" :hw="sys?.hwaccel" />
    </template>
    <template v-else>
      <section v-for="b in blocks" :key="b.id" class="sect"><h2 class="sect__title mb-2">{{ $t(`cfg.block.${b.id}`) }}</h2>
        <SettingRow v-for="d in b.defs" :key="d.path" :def="d" :lit="lit === settingId(d)" :hw="sys?.hwaccel" />
        <div v-if="b.id === 'place' && sys?.cache" class="set"><span class="set__main"><span class="set__name">{{ $t('admin.cacheUsed', { a: fmt.size(sys.cache.usedBytes), b: fmt.size(sys.cache.limitBytes) }) }}</span><span class="set__note">{{ $t('admin.cacheFreeNote') }}</span></span><button type="button" class="btn btn--ghost btn--sm" :disabled="busy || !sys.cache.usedBytes" @click="freeing = true">{{ $t('admin.cacheFree') }}</button></div>
      </section>
      <p v-if="topic === 'info'" class="sect__lead mt-8"><NuxtLink class="link" to="/admin/plugins/providers">{{ $t('cfg.toProviders') }}</NuxtLink></p>
    </template>
    <Confirm v-model:open="freeing" :title="$t('cfg.cacheQ')" :text="$t('cfg.cacheText')" :action="$t('admin.cacheFree')" :busy="busy" @confirm="freeCache" />
  </div>
</template>

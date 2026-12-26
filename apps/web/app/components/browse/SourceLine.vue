<script setup lang="ts">
// Кто ещё ищет и кто не ответил. Строка стоит на месте всё время поиска, чтобы список под ней не прыгал
const props = defineProps<{ sources: StreamSource[], busy: boolean, found: number, /** заглядываем внутрь найденного */ look?: { done: number, total: number } | null, /** что умеют эти источники: знак тем, у кого нет своего */ ability: string }>()
defineEmits<{ retry: [] }>()
const { t } = useI18n()
const fmt = useFmt()
const auth = useAuth()
const open = ref(false)
const names = (l: StreamSource[]) => l.map(s => s.name).join(', ')
const waiting = computed(() => props.sources.filter(isSearching))
const failed = computed(() => props.sources.filter(isSilent))
const looking = computed(() => !props.busy && !!props.look?.total && props.look.done < props.look.total)
const text = computed(() => (looking.value ? t('stream.look', { a: props.look!.done, b: props.look!.total }) : props.busy
  ? waiting.value.length ? t('stream.waiting', { names: names(waiting.value) }) : t('stream.start')
  : failed.value.length ? t('release.failed', { names: names(failed.value) }) : t('stream.done', { n: props.found })))
const say = (s: StreamSource) => (s.state === 'done' ? [t('stream.found', { n: s.count }), t('stream.took', { n: (s.tookMs / 1000).toLocaleString(fmt.locale.value, { maximumFractionDigits: 1 }) })] : [(auth.isAdmin && s.error) || t(`stream.state.${s.state}`)])
const ICONS: Record<StreamSource['state'], string> = { search: 'ph:circle-notch', slow: 'ph:circle-notch', done: 'ph:check', failed: 'ph:warning', resting: 'ph:moon', offline: 'ph:cloud-slash', account: 'ph:sign-in' }
/** Этим источникам нужен вход самого человека: повтор не поможет */
const asks = computed(() => props.sources.some(s => s.state === 'account'))
</script>

<template>
  <div class="srcs">
    <p class="srcs__line"><Ic v-if="busy || looking" n="ph:circle-notch" class="spin" /><span v-if="busy && waiting.length" class="srcs__icons"><PluginIcon v-for="s in waiting.slice(0, 3)" :key="s.id" :icon="s.icon ?? null" :ability="ability" :size="20" /></span><span class="srcs__text" role="status">{{ text }}</span>
      <NuxtLink v-if="!busy && asks" class="link" to="/settings/plugins">{{ $t('acct.connect') }}</NuxtLink>
      <button v-if="!busy && !looking && failed.length" type="button" class="icon-btn icon-btn--sm" :aria-label="$t('act.retry')" :title="$t('act.retry')" @click="$emit('retry')"><Ic n="ph:arrow-clockwise" /></button>
      <slot />
      <button v-if="sources.length" type="button" class="icon-btn icon-btn--sm" :aria-expanded="open" :aria-label="$t('stream.who')" :title="$t('stream.who')" @click="open = !open"><Ic :n="open ? 'ph:caret-up' : 'ph:caret-down'" /></button></p>
    <ul v-if="open" class="srcs__list"><li v-for="s in sources" :key="s.id"><PluginIcon :icon="s.icon ?? null" :ability="ability" :size="20" /><span class="line__main">{{ s.name }}</span><span class="srcs__state"><Dots :parts="say(s)" /></span><Ic :n="ICONS[s.state]" :class="{ spin: isSearching(s) }" /></li></ul>
  </div>
</template>

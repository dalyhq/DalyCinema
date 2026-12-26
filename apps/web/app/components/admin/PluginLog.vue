<script setup lang="ts">
import type { PluginLogLine } from '~/api/types'
import { api } from '~/api/client'
// Живой журнал: спрашиваем только новое, свежее сверху
const props = defineProps<{ id: string }>()
const fmt = useFmt()
const lines = shallowRef<PluginLogLine[] | null>(null)
const problem = ref('')
const live = ref(true)
const level = ref<'all' | 'warn' | 'error'>('all')
const visible = useDocumentVisibility()
async function read() {
  try {
    const after = lines.value?.[0]?.at
    const fresh = (await api.get<PluginLogLine[]>(`/admin/plugins/${props.id}/log`, { after })).sort((a, b) => b.at.localeCompare(a.at))
    // Старый сервер `after` не понимает и отдаёт всё: повторы отбрасываем
    const known = new Set((lines.value ?? []).slice(0, 200).map(l => l.at + l.text))
    lines.value = [...fresh.filter(l => !known.has(l.at + l.text)), ...(lines.value ?? [])].slice(0, 500)
    problem.value = ''
  }
  catch (e) { problem.value = fmt.error(e) }
}
read()
useIntervalFn(() => { if (live.value && visible.value === 'visible') read() }, 2500)
defineExpose({ read })
const shown = computed(() => (lines.value ?? []).filter(l => level.value === 'all' || l.level === 'error' || (level.value === 'warn' && l.level === 'warn')))
</script>

<template>
  <div>
    <div class="logbar"><div class="seg -ml-3" role="radiogroup" :aria-label="$t('srv.level')"><button v-for="x in (['all', 'warn', 'error'] as const)" :key="x" type="button" role="radio" :aria-checked="level === x" @click="level = x">{{ $t(`srv.levels.${x}`) }}</button></div><button type="button" class="btn btn--text btn--sm" :aria-pressed="live" @click="live = !live"><Ic :n="live ? 'ph:pause' : 'ph:play'" /><span>{{ $t(live ? 'srv.freeze' : 'srv.live') }}</span></button></div>
    <p v-if="problem" class="err">{{ problem }}</p>
    <p v-if="lines && !shown.length" class="field__hint py-4">{{ $t(lines.length ? 'srv.noLines' : 'plugin.logEmpty') }}</p>
    <ol v-else class="plug__log plug__log--tall" tabindex="0" :aria-label="$t('plugin.log')"><li v-for="l in shown" :key="l.at + l.text" :class="`is-${l.level}`"><time :datetime="l.at">{{ stamp(l.at, fmt.locale.value) }}</time><span>{{ l.text }}</span></li></ol>
  </div>
</template>

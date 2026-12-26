<script setup lang="ts">
import type { Feed, LogLine } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const LEVELS = ['error', 'warn', 'info', 'debug'] as const
const level = ref<typeof LEVELS[number]>('info')
const q = ref('')
const asked = refDebounced(q, 300)
const lines = shallowRef<LogLine[]>([])
/** Пришло, пока читают ниже: не сдвигаем то, на что смотрят */
const queue = shallowRef<LogLine[]>([])
const next = ref<string | null>(null)
const live = ref(true)
const visible = useDocumentVisibility()
const ask = computed(() => ({ level: level.value, q: asked.value.trim() }))
const id = (l: LogLine) => l.at + l.target + l.text
const { data, error, pending, reload } = useLoad(s => api.get<Feed<LogLine>>('/admin/logs', ask.value, s), [ask])
const { old } = useOldServer(error)
watch(data, (d) => { lines.value = d?.items ?? []; next.value = d?.next ?? null; queue.value = [] })
const away = () => scrollY > 160
const show = () => { lines.value = joinFresh(queue.value, lines.value, id); queue.value = [] }
const lost = ref(false)
let asking = false
async function fresh() {
  if (asking) return
  asking = true
  const was = ask.value
  try {
    const got = await api.get<Feed<LogLine>>('/admin/logs', { ...was, after: (queue.value[0] ?? lines.value[0])?.at })
    lost.value = false
    // Пока ждали, сменили фильтр: ответ уже не к месту
    if (was === ask.value) { queue.value = joinFresh(got.items, queue.value, id); if (!away()) show() }
  }
  catch (e) { lost.value = !(e instanceof ApiFailure && e.status === 404) }
  asking = false
}
useIntervalFn(() => { if (live.value && data.value && visible.value === 'visible') fresh() }, 2500)
useEventListener('scroll', () => { if (queue.value.length && !away()) show() }, { passive: true })
const top = () => { show(); scrollTo({ top: 0 }) }
const { busy, act } = useAct()
const older = () => act(async () => { const d = await api.get<Feed<LogLine>>('/admin/logs', { ...ask.value, before: next.value }); lines.value = [...lines.value, ...d.items]; next.value = d.next })
async function copy() {
  try { await navigator.clipboard.writeText(lines.value.map(l => `${l.at} ${l.level.toUpperCase()} ${l.target}: ${l.text}`).join('\n')); ui.toast(t('srv.copied')) }
  catch { ui.toast(t('srv.copyFailed')) }
}
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.logs') }}</h1><div v-if="!old" class="page__end admin__find"><input v-model="q" class="input input--sm" type="search" :placeholder="$t('srv.logFind')" :aria-label="$t('srv.logFind')"></div></div>
    <StateBlock v-if="old" icon="ph:list-magnifying-glass" :title="$t('ovw.old')" :text="$t('ovw.oldText')" />
    <template v-else>
      <div class="logbar logbar--stick"><div class="seg -ml-3" role="radiogroup" :aria-label="$t('srv.level')"><button v-for="x in LEVELS" :key="x" type="button" role="radio" :aria-checked="level === x" @click="level = x">{{ $t(`srv.levels.${x}`) }}</button></div><span class="logbar__end"><button type="button" class="btn btn--text btn--sm" :disabled="!lines.length" @click="copy"><Ic n="ph:copy" /><span>{{ $t('srv.copy') }}</span></button><button type="button" class="btn btn--text btn--sm" :aria-pressed="live" @click="live = !live"><Ic :n="live ? 'ph:pause' : 'ph:play'" /><span>{{ $t(live ? 'srv.freeze' : 'srv.live') }}</span></button></span></div>
      <p class="sr-only" aria-live="polite">{{ live ? $t('srv.liveOn') : '' }}</p>
      <p v-if="lost" class="err">{{ $t('srv.lost') }}</p>
      <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
      <p v-else-if="data && !lines.length && !pending" class="sect__lead">{{ $t('srv.noLines') }}</p>
      <ol v-else class="loglist"><li v-for="l in lines" :key="id(l)" :class="`is-${l.level}`"><span class="loglist__head"><time :datetime="l.at">{{ stamp(l.at, fmt.locale.value) }}</time><span>{{ l.target }}</span></span><span class="loglist__text">{{ l.text }}</span></li></ol>
      <button v-if="next" type="button" class="btn btn--ghost mt-5" :disabled="busy" @click="older">{{ $t('srv.older') }}</button>
      <p v-else-if="lines.length" class="field__hint mt-5">{{ $t('srv.logEnd') }}</p>
      <button v-if="queue.length" type="button" class="btn btn--sm lognew" @click="top"><Ic n="ph:arrow-up" /><span>{{ $t('srv.fresh', { n: queue.length }, queue.length) }}</span></button>
    </template>
  </div>
</template>

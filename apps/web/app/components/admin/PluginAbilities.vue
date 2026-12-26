<script setup lang="ts">
import type { Plugin, PluginAbility, PluginTrial } from '~/api/types'
import { api } from '~/api/client'
// Что из умений плагина работает: когда было в последний раз, за сколько, и кнопка попробовать каждое
const props = defineProps<{ p: Plugin }>()
const { t } = useI18n()
const fmt = useFmt()
const rows = computed(() => props.p.provides.map(a => ({ a, s: props.p.abilities?.find(x => x.ability === a) ?? null })))
const q = useLocalStorage('dc_source_q', '')
const asks = (a: PluginAbility) => ['indexer', 'subtitles', 'metadata'].includes(a)
const open = ref<PluginAbility | null>(null)
const looking = ref(false)
const seen = shallowRef<PluginTrial | null>(null)
function toggle(a: PluginAbility) { open.value = open.value === a ? null : a; seen.value = null; if (open.value && !asks(a)) look() }
async function look() {
  looking.value = true
  try { seen.value = await api.post<PluginTrial>(`/admin/plugins/${props.p.id}/try`, { ability: open.value, q: q.value.trim() || undefined }) }
  catch (e) { seen.value = { ok: false, error: fmt.error(e), tookMs: 0 } }
  looking.value = false
}
const sec = (ms: number) => t('plg.sec', { s: decimal(ms / 1000, fmt.locale.value, ms < 1000 ? 2 : 1) })
</script>

<template>
  <div class="lines">
    <div v-for="{ a, s } in rows" :key="a" class="ability">
      <div class="line"><Ic class="line__ic" :n="signOf(a)" /><span class="line__main"><span class="line__name whitespace-normal!">{{ $t(`plugin.can.${a}`) }}</span>
        <span v-if="s?.error" class="line__meta text-danger! whitespace-normal! wrap-anywhere">{{ s.error }}</span>
        <span class="line__meta"><Dots v-if="s" :parts="[fmt.ago(s.lastAt), sec(s.lastMs), $t('trial.calls', { n: s.calls }, s.calls), s.failures ? $t('trial.failures', { n: s.failures }, s.failures) : null]" /><template v-else>{{ $t('trial.never') }}</template></span></span>
      <button type="button" class="btn btn--ghost btn--sm" :aria-expanded="open === a" @click="toggle(a)">{{ $t(open === a ? 'act.collapse' : 'trial.try') }}</button></div>
      <div v-if="open === a" class="ability__in">
        <form v-if="asks(a)" class="flex max-w-[420px] gap-2" @submit.prevent="look"><input v-model="q" class="input input--sm min-w-0 flex-1" type="search" :placeholder="$t('source.tryQuery')" :aria-label="$t('source.tryQuery')"><button class="btn btn--ghost h-10! flex-none" :disabled="looking">{{ $t('trial.go') }}</button></form>
        <p v-if="looking" class="line__meta flex items-center gap-2" role="status"><Ic n="ph:circle-notch" class="spin" />{{ $t('trial.waits') }}</p>
        <template v-else-if="seen">
          <p role="status" class="text-sm wrap-anywhere" :class="seen.ok ? 'text-fg-2' : 'text-danger'">{{ seen.ok ? seen.dry ? $t('trial.dry') : $t(seen.count != null ? 'trial.fineCount' : 'trial.fine', { time: sec(seen.tookMs), n: seen.count ?? 0 }) : seen.error || $t('err.common') }}</p>
          <div class="ability__two"><section v-if="seen.sent"><h3 class="plug__title">{{ $t('trial.sent') }}</h3><pre tabindex="0">{{ seen.sent }}</pre></section><section v-if="seen.got"><h3 class="plug__title">{{ $t('trial.got') }}</h3><pre tabindex="0">{{ seen.got }}</pre></section></div>
        </template>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ability + .ability { border-top: 1px solid var(--hair); }
.ability .line { border: 0; }
.ability__in { display: grid; gap: 14px; padding: 2px 0 24px 36px; }
.ability__two { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 320px), 1fr)); gap: 16px 24px; }
.ability__two section { min-width: 0; }
pre { max-height: 320px; overflow: auto; margin: 0; padding: 12px 14px; border-radius: 10px; background: var(--fill-1); color: var(--text-2); font-size: 12px; line-height: 1.5; white-space: pre-wrap; overflow-wrap: anywhere; }
@media (max-width: 699px) { .ability__in { padding-left: 0; } }
</style>

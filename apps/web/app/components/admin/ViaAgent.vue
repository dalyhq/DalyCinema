<script setup lang="ts">
import type { HomeAgentState } from '~/api/types'
import type { FieldValue } from '~/utils/adminMap'
// Переключатель «Через домашнего агента» — один и тот же у источника и у плагина
const props = defineProps<{ value: boolean, agent: HomeAgentState | null, save: (v: FieldValue) => Promise<unknown>, /** внутри формы: сохраняет она */ quiet?: boolean }>()
const { t } = useI18n()
const ready = computed(() => !!props.agent && agentReady(props.agent))
const away = computed(() => props.value && !!props.agent && !agentOnline(props.agent))
const note = computed(() => t(!props.agent ? 'homeAgent.viaNote' : !ready.value ? 'homeAgent.viaNone' : away.value ? 'homeAgent.viaAway' : 'homeAgent.viaNote'))
</script>

<template><AutoRow :name="$t('homeAgent.via')" :note="note" kind="switch" :value="value" :save="save" :quiet="quiet" :disabled="!value && !ready"><NuxtLink v-if="agent && (!ready || away)" class="link justify-self-start text-[13px]" to="/admin/agent">{{ $t(ready ? 'homeAgent.open' : 'homeAgent.setup') }}</NuxtLink></AutoRow></template>

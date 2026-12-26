<script setup lang="ts">
import type { HomeAgentState } from '~/api/types'
import type { FieldValue } from '~/utils/adminMap'
// Переключатель «Через домашнего агента» — один и тот же у источника и у плагина
const props = defineProps<{ value: boolean, agent: HomeAgentState | null, save: (v: FieldValue) => Promise<unknown>, /** внутри формы: сохраняет она */ quiet?: boolean }>()
const { t } = useI18n()
const note = computed(() => t(!props.agent ? 'homeAgent.viaNote' : !props.agent.token ? 'homeAgent.viaNone' : props.value && !props.agent.online ? 'homeAgent.viaAway' : 'homeAgent.viaNote'))
</script>

<template><AutoRow :name="$t('homeAgent.via')" :note="note" kind="switch" :value="value" :save="save" :quiet="quiet" :disabled="!value && !agent?.token"><NuxtLink v-if="agent && (!agent.token || (value && !agent.online))" class="link justify-self-start text-[13px]" to="/admin/agent">{{ $t(agent.token ? 'homeAgent.open' : 'homeAgent.setup') }}</NuxtLink></AutoRow></template>

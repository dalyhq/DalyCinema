<script setup lang="ts">
import type { HubAgent } from '~/api/types'
// Компьютер, привязанный к DalyHub: он один на все приложения Daly, и настраивают его там
const props = defineProps<{ hub: HubAgent, /** общий компьютер сервера, а не свой */ shared?: boolean }>()
const { t } = useI18n()
const c = computed(() => props.hub.computer)
const title = computed(() => c.value?.name ?? t(props.hub.known ? 'hub.noComputer' : 'hub.silent', { name: props.hub.name }))
const text = computed(() => (c.value ? null : t(!props.hub.known ? 'hub.silentNote' : props.shared ? 'hub.noSharedNote' : 'hub.noOwnNote', { name: props.hub.name })))
const facts = computed(() => (c.value ? [t(c.value.online ? 'ownAgent.online' : 'ownAgent.sharedOff'), t('hub.via', { name: props.hub.name })] : []))
</script>

<template>
  <div class="notice2" role="status">
    <Ic :n="c?.online ? 'ph:house-line' : 'ph:cloud-slash'" />
    <div class="notice2__main"><b>{{ title }}</b><span v-if="facts.length"><Dots :parts="facts" /></span><span v-if="c?.online && c.homeNetwork">{{ $t('homeAgent.netOpen') }}</span><span v-if="text">{{ text }}</span></div>
    <a class="btn btn--text notice2__end" :href="hubPage(hub.url, shared ? 'manage/agent' : 'profile/agent')" target="_blank" rel="noopener"><span>{{ $t('hub.set') }}</span><Ic n="ph:arrow-square-out" /></a>
  </div>
</template>

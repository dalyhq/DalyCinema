<script setup lang="ts">
import type { PluginAccess } from '~/api/types'
// Куда плагин ходит и что видит. При обновлении новое — первым и с пометкой: на него и соглашаются
const props = withDefaults(defineProps<{ hosts: string[], access?: PluginAccess[] | null, home?: boolean, newHosts?: string[], newAccess?: PluginAccess[] }>(), { access: null, home: false, newHosts: () => [], newAccess: () => [] })
const { t } = useI18n()
interface Right { key: string, icon: string, text: string, fresh?: boolean, shut?: boolean }
const rights = computed<Right[]>(() => {
  const hosts = props.hosts.map((h): Right => ({ key: h, icon: 'ph:globe-simple', text: h.startsWith('*.') ? t('plg.goesAll', { host: h.slice(2) }) : t('plg.goes', { host: h }), fresh: props.newHosts.includes(h) }))
  const sees = (props.access ?? []).map((a): Right => ({ key: a, icon: 'ph:eye', text: t(`plg.access.${a}`), fresh: props.newAccess.includes(a) }))
  const open = [...hosts, ...sees]
  return [
    ...open.filter(r => r.fresh), ...open.filter(r => !r.fresh),
    ...(props.hosts.length ? [] : [{ key: 'offline', icon: 'ph:cloud-slash', text: t('plg.offline'), shut: true }]),
    // Старый сервер про доступы не говорит: за него не обещаем
    ...(props.access && !props.access.length ? [{ key: 'blind', icon: 'ph:eye-slash', text: t('plg.blind'), shut: true }] : []),
    props.home ? { key: 'home', icon: 'ph:house-line', text: t('plg.home') } : { key: 'safe', icon: 'ph:shield-check', text: t('plg.noHome'), shut: true },
  ]
})
</script>

<template><ul class="can"><li v-for="r in rights" :key="r.key" :class="{ 'is-shut': r.shut }"><Ic :n="r.icon" /><span>{{ r.text }}<b v-if="r.fresh" class="can__new">{{ $t('plg.fresh') }}</b></span></li></ul></template>

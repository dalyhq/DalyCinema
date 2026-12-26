<script setup lang="ts">
import type { Provider } from '~/api/types'
// Порядок поставщиков: выше — важнее. Плагины стоят рядом со своими
const props = defineProps<{ kind: Provider['kinds'][number], providers: Provider[], label: string }>()
const model = defineModel<string[]>({ required: true })
const { t } = useI18n()
const options = computed(() => [
  ...props.providers.filter(p => p.kinds.includes(props.kind)).map(p => ({ value: p.id, label: p.ready ? p.name : `${p.name} — ${p.note || t('plg.notReady')}` })),
  // Плагин удалили, а в порядке он остался
  ...model.value.filter(id => !props.providers.some(p => p.id === id)).map(id => ({ value: id, label: `${id} — ${t('plg.goneProvider')}` })),
])
</script>

<template><OrderList v-model="model" :options="options" :label="label" :add="$t('plg.addProvider')"><template #mark="{ value }"><PluginIcon :icon="providers.find(p => p.id === value)?.icon" :ability="value.startsWith('plugin:') ? 'metadata' : value" :size="32" /></template></OrderList></template>

<script setup lang="ts">
import type { PluginSection } from '~/api/types'
import { api } from '~/api/client'
// Блоки плагинов на странице тайтла: страница их не ждёт, а нечего показать — раздела нет
const props = defineProps<{ titleId: string }>()
const list = shallowRef<PluginSection[]>([])
onMounted(async () => { list.value = await api.get<PluginSection[]>('/plugins/sections', { title: props.titleId }).catch(() => []) })
const go = (p: PluginSection, path: string) => navigateTo({ path: `/plugin/${p.pluginId}`, query: { path } })
</script>

<template>
  <section v-for="p in list" :key="p.pluginId" class="block" :aria-label="p.title">
    <div class="block__head"><PluginIcon :icon="p.icon" ability="section" :size="32" /><h2 class="block__title">{{ p.title }}</h2></div>
    <div class="px-(--pad)"><PluginBlocks :blocks="p.blocks" :busy="false" @go="path => go(p, path)" /></div>
  </section>
</template>

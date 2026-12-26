<script setup lang="ts">
// Снимки плагина: лента, а по нажатию — во весь экран. Стрелки листают
const props = defineProps<{ shots?: string[] | null, name: string }>()
const lost = ref<string[]>([])
const list = computed(() => (props.shots ?? []).map(ownImage).filter((x): x is string => !!x && !lost.value.includes(x)).slice(0, 4))
const at = ref(-1)
const open = computed({ get: () => at.value >= 0, set: (o) => { if (!o) at.value = -1 } })
const go = (by: number) => { at.value = (at.value + by + list.value.length) % list.value.length }
useEventListener(window, 'keydown', (e) => { if (open.value && e.key === 'ArrowLeft') go(-1); else if (open.value && e.key === 'ArrowRight') go(1) })
</script>

<template>
  <div v-if="list.length">
    <ul class="shots" :aria-label="$t('plg.shots')"><li v-for="(s, i) in list" :key="s"><button type="button" :aria-label="$t('plg.shotOpen', { n: i + 1, total: list.length })" @click="at = i"><img :src="s" alt="" loading="lazy" @error="lost.push(s)"></button></li></ul>
    <Modal v-model:open="open" :title="name" wide><div class="shot"><img v-if="open" :src="list[at]" :alt="$t('plg.shot', { n: at + 1, total: list.length })"><div v-if="list.length > 1" class="shot__nav"><button type="button" class="icon-btn" :aria-label="$t('plg.shotPrev')" @click="go(-1)"><Ic n="ph:caret-left" /></button><span role="status">{{ $t('plg.shotOf', { n: at + 1, total: list.length }) }}</span><button type="button" class="icon-btn" :aria-label="$t('plg.shotNext')" @click="go(1)"><Ic n="ph:caret-right" /></button></div></div></Modal>
  </div>
</template>

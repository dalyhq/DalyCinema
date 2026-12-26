<script setup lang="ts">
const props = defineProps<{ from: string, to: string, /** длина серии, а не фильма */ episodes?: boolean }>()
defineEmits<{ change: [v: { minutesFrom: string, minutesTo: string }] }>()
const { lengthName } = useFilters()
const now = computed(() => (props.from || props.to ? `${props.from}-${props.to}` : ''))
// Отрезок из чужой ссылки остаётся в ряду, пока выбран
const spans = computed(() => { const own = lengths(!!props.episodes); return ['', ...own, ...(now.value && !own.includes(now.value) ? [now.value] : [])].map(v => { const [from = '', to = ''] = v.split('-'); return { v, from, to } }) })
</script>

<template>
  <div class="chips" role="radiogroup" :aria-label="$t(episodes ? 'filt.lengthEp' : 'filt.length')"><button v-for="s in spans" :key="s.v" type="button" role="radio" class="chip" :aria-checked="now === s.v" @click="$emit('change', { minutesFrom: s.from, minutesTo: s.to })">{{ s.v ? lengthName(s.from, s.to) : $t('cat.any') }}</button></div>
</template>

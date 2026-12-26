<script setup lang="ts">
// Годы от и до. Перепутанные местами меняем сами, недописанные не берём
const props = defineProps<{ from: string, to: string, min?: number, max?: number }>()
const emit = defineEmits<{ change: [v: { yearFrom: string, yearTo: string }] }>()
const a = ref('')
const b = ref('')
watch(() => [props.from, props.to], () => { a.value = props.from; b.value = props.to }, { immediate: true })
const year = (v: string) => (/^(18|19|20|21)\d\d$/.test(v.trim()) ? v.trim() : '')
function put() {
  const [x, y] = [year(a.value), year(b.value)]
  emit('change', x && y && x > y ? { yearFrom: y, yearTo: x } : { yearFrom: x, yearTo: y })
}
</script>

<template>
  <form class="fgroup__years" @submit.prevent="put"><input v-model="a" class="input input--sm" inputmode="numeric" maxlength="4" :placeholder="String(min ?? 1950)" :aria-label="$t('cat.yearFrom')" @change="put"><span aria-hidden="true">—</span><input v-model="b" class="input input--sm" inputmode="numeric" maxlength="4" :placeholder="String(max ?? new Date().getFullYear())" :aria-label="$t('cat.yearTo')" @change="put"></form>
</template>

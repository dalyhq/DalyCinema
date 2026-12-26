<script setup lang="ts">
// Несколько слов чипами: Enter или запятая добавляет, Backspace в пустом поле убирает последнее
const props = defineProps<{ id?: string, label: string, /** подсказки браузера */ hints?: string[] }>()
const model = defineModel<string[]>({ required: true })
const text = ref('')
const listId = useId()
function add(all = false) {
  const parts = text.value.split(',').map(x => x.trim()).filter(Boolean)
  if (parts.length) model.value = [...new Set([...model.value, ...parts])]
  if (all || parts.length) text.value = ''
}
const keys = (e: KeyboardEvent) => {
  if (e.key === 'Enter' && text.value.trim()) { e.preventDefault(); add() }
  else if (e.key === 'Backspace' && !text.value) model.value = model.value.slice(0, -1)
}
watch(text, (v) => { if (v.includes(',')) add() })
const left = computed(() => props.hints?.filter(h => !model.value.includes(h)).slice(0, 200))
</script>

<template>
  <div class="input tags">
    <span v-for="v in model" :key="v" class="tags__one">{{ v }}<button type="button" :aria-label="$t('settings.remove', { name: v })" @click="model = model.filter(x => x !== v)"><Ic n="ph:x" /></button></span>
    <input :id="id" v-model="text" :aria-label="label" :list="left?.length ? listId : undefined" @keydown="keys" @blur="add(true)">
    <datalist v-if="left?.length" :id="listId"><option v-for="h in left" :key="h" :value="h" /></datalist>
  </div>
</template>

<script setup lang="ts">
import type { TitleDetail } from '~/api/types'
// Заявка на сериал: какие сезоны добавить
const props = defineProps<{ title: TitleDetail, season?: number | null }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ saved: [] }>()
const fmt = useFmt()
const { busy, ask } = useFollow()
const picked = ref<number[]>([])
const note = ref('')
const all = computed(() => props.title.seasons.filter(s => s.number > 0).map(s => s.number))
watch(open, (o) => { if (o) { picked.value = props.season != null ? [props.season] : [...all.value]; note.value = '' } }, { immediate: true })
const toggle = (n: number) => { picked.value = picked.value.includes(n) ? picked.value.filter(x => x !== n) : [...picked.value, n].sort((a, b) => a - b) }
const whole = computed(() => all.value.every(n => picked.value.includes(n)))
async function submit() { if (await ask(props.title.id, whole.value ? undefined : picked.value, note.value)) { open.value = false; emit('saved') } }
</script>

<template>
  <Modal v-model:open="open" :title="$t('request.title', { title: title.title })">
    <form class="form" @submit.prevent="submit">
      <div v-if="title.seasons.length > 1" class="field"><span class="field__label">{{ $t('request.seasons') }}</span><div class="chips"><button type="button" class="chip" :aria-pressed="whole" @click="picked = whole ? [] : [...all]">{{ $t('request.all') }}</button><button v-for="s in title.seasons" :key="s.id" type="button" class="chip" :aria-pressed="picked.includes(s.number)" @click="toggle(s.number)">{{ fmt.seasonName(s.number, s.name) }}</button></div></div>
      <label class="field"><span class="field__label">{{ $t('request.note') }}</span><input v-model="note" class="input" maxlength="300" :placeholder="$t('request.noteHint')"></label>
      <div class="form__actions"><button class="btn btn--play" :disabled="busy || !picked.length">{{ $t('request.act') }}</button></div>
    </form>
  </Modal>
</template>

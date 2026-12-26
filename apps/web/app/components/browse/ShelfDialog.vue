<script setup lang="ts">
import type { OwnShelf } from '~/api/types'
// Название полки: новой — из отбора, своей — другое
const props = defineProps<{ shelf?: OwnShelf, draft?: Pick<OwnShelf, 'section' | 'source' | 'query' | 'title'> }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ saved: [s: OwnShelf] }>()
const { t } = useI18n()
const own = useOwnShelves()
const { busy, act } = useAct()
const title = ref('')
const home = ref(false)
watch(open, (o) => { if (o) { title.value = props.shelf?.title ?? props.draft?.title.slice(0, 60) ?? ''; home.value = props.shelf?.home ?? false } })
async function save() {
  let made: OwnShelf | undefined
  const b = { title: title.value.trim(), home: home.value }
  if (!await act(async () => { made = props.shelf ? await own.edit(props.shelf.id, b) : await own.create({ ...props.draft!, ...b }) }, t('myShelf.saved', { name: b.title }))) return
  open.value = false
  emit('saved', made!)
}
</script>

<template>
  <Modal v-model:open="open" :title="$t(shelf ? 'myShelf.rename' : 'myShelf.save')">
    <form class="form" @submit.prevent="save">
      <label class="field"><span class="field__label">{{ $t('myShelf.name') }}</span><input v-model="title" class="input" maxlength="60" autofocus @focus="($event.target as HTMLInputElement).select()"></label>
      <div class="own__home"><span>{{ $t('myShelf.home') }}</span><Toggle v-model="home" :label="$t('myShelf.home')" /></div>
      <p v-if="!shelf" class="field__hint">{{ $t('myShelf.live') }}</p>
      <div class="form__actions"><button type="submit" class="btn btn--play" :disabled="busy || !title.trim()">{{ $t('myShelf.do') }}</button><button type="button" class="btn btn--text" @click="open = false">{{ $t('act.cancel') }}</button></div>
    </form>
  </Modal>
</template>

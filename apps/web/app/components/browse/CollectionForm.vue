<script setup lang="ts">
import type { Collection } from '~/api/types'
import { api } from '~/api/client'
// Новая подборка или правка названия и видимости
const props = defineProps<{ collection?: Collection | null }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ saved: [c: Collection] }>()
const { busy, act } = useAct()
const title = ref('')
const shared = ref(false)
watch(open, (o) => { if (o) { title.value = props.collection?.title ?? ''; shared.value = props.collection?.shared ?? false } }, { immediate: true })
const save = () => act(async () => {
  const c = props.collection
  // Скрыть чужую общую подборку сервер не даст: видимость шлёт только владелец
  const body = { title: title.value.trim(), ...(c?.mine !== false && { shared: shared.value }) }
  const saved = c ? await api.patch<Collection>(`/collections/${c.id}`, body) : await api.post<Collection>('/collections', body)
  open.value = false
  emit('saved', saved)
})
</script>

<template>
  <Modal v-model:open="open" :title="$t(collection ? 'coll.edit' : 'coll.new')">
    <form class="form" @submit.prevent="save">
      <label class="field"><span class="field__label">{{ $t('admin.libName') }}</span><input v-model="title" class="input" maxlength="100" required></label>
      <div v-if="collection?.mine !== false" class="line border-0! p-0!"><span class="line__main"><span class="line__name">{{ $t('coll.share') }}</span><span class="line__meta">{{ $t('coll.shareNote') }}</span></span><Toggle v-model="shared" :label="$t('coll.share')" /></div>
      <div class="form__actions"><button class="btn btn--play" :disabled="busy || !title.trim()">{{ $t(collection ? 'act.save' : 'coll.create') }}</button></div>
    </form>
  </Modal>
</template>

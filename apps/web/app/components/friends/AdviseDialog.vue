<script setup lang="ts">
import type { Friend } from '~/api/types'
import { api } from '~/api/client'
// «Посоветовать другу»: кому и пара слов
const props = defineProps<{ titleId: string, name: string }>()
const open = defineModel<boolean>('open', { required: true })
const { busy, act } = useAct()
const list = shallowRef<Friend[] | null>(null)
const error = shallowRef<unknown>(null)
const note = ref('')
const sent = reactive(new Set<string>())
async function load() {
  error.value = null
  try { list.value = (await loadFriends()).friends.filter(f => f.here) }
  catch (e) { error.value = e }
}
watch(open, (o) => { if (o) { note.value = ''; sent.clear(); load() } }, { immediate: true })
const send = async (f: Friend) => { if (await act(() => api.post(`/friends/${f.id}/advice`, { titleId: props.titleId, note: note.value.trim() || undefined }))) sent.add(f.id) }
</script>

<template>
  <Modal v-model:open="open" :title="$t('friends.adviseTitle', { title: name })">
    <ErrorBlock v-if="error" :error="error" @retry="load" />
    <div v-else-if="!list" class="grid gap-3"><div v-for="n in 3" :key="n" class="sk h-12" /></div>
    <p v-else-if="!list.length" class="field__hint">{{ $t('friends.noneHere') }} <NuxtLink class="link" to="/friends">{{ $t('friends.title') }}</NuxtLink></p>
    <template v-else>
      <label class="field"><span class="field__label">{{ $t('friends.note') }}</span><input v-model="note" class="input" maxlength="200" autocomplete="off"></label>
      <ul class="lines mt-4"><li v-for="f in list" :key="f.id" class="line min-h-14! py-2!"><FriendFace :name="f.name" :src="f.avatarUrl" :online="f.online" /><span class="line__main"><span class="line__name">{{ f.name }}</span></span>
        <span v-if="sent.has(f.id)" class="room__state is-ready" role="status"><Ic n="ph:check" />{{ $t('friends.sent') }}</span><button v-else type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="send(f)">{{ $t('friends.advise') }}</button></li></ul>
    </template>
  </Modal>
</template>

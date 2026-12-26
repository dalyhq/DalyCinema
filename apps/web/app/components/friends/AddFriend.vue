<script setup lang="ts">
import type { FoundPerson } from '~/api/types'
import { api } from '~/api/client'
// Добавить друга: человек с этого сервера — по имени, любой другой — по ссылке
const props = defineProps<{ link?: string | null, provider?: string | null }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ changed: [] }>()
const { t } = useI18n()
const ui = useUi()
const fmt = useFmt()
const q = ref('')
const found = shallowRef<FoundPerson[] | null>(null)
let run = 0
async function find() {
  const own = ++run
  const text = q.value.trim()
  if (text.length < 2) { found.value = null; return }
  try { const r = await api.get<FoundPerson[]>('/friends/search', { q: text }); if (own === run) found.value = r }
  catch (e) { if (own === run) ui.toast(fmt.error(e)) }
}
watchDebounced(q, find, { debounce: 250 })
watch(open, () => { q.value = ''; found.value = null })
const { busy, add } = useFriends(async () => { emit('changed'); await find() })
async function copy() {
  try { await navigator.clipboard.writeText(props.link!); ui.toast(t('room.copied')) }
  catch { ui.toast(props.link!, { long: true }) }
}
</script>

<template>
  <Modal v-model:open="open" :title="$t('friends.add')">
    <label class="field"><span class="field__label">{{ $t('friends.byName') }}</span><input v-model="q" class="input" type="search" maxlength="80" autocomplete="off"></label>
    <p v-if="found && !found.length" class="field__hint mt-3" role="status">{{ $t('friends.nobody') }}</p>
    <ul v-else-if="found" class="lines mt-3"><li v-for="p in found" :key="p.id" class="line min-h-14! py-2!"><FriendFace :name="p.name" :src="p.avatarUrl" /><span class="line__main"><span class="line__name">{{ p.name }}</span></span>
      <span v-if="p.relation === 'friend' || p.relation === 'outgoing'" class="line__meta flex-none">{{ $t(p.relation === 'friend' ? 'friends.already' : 'friends.waits') }}</span>
      <button v-else type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="add(p)">{{ $t(p.relation === 'incoming' ? 'friends.accept' : 'friends.ask') }}</button></li></ul>
    <template v-if="link"><h3 class="sheet__title mt-7!">{{ $t('friends.byLink') }}</h3><p class="field__hint">{{ $t('friends.linkNote', { name: provider }) }}</p><button type="button" class="btn btn--ghost mt-4" @click="copy"><Ic n="ph:link-simple" /><span>{{ $t('room.copy') }}</span></button></template>
  </Modal>
</template>

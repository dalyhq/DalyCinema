<script setup lang="ts">
import type { Playlist } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// «В плейлист»: одно нажатие — и готово, новый создаётся тут же
const ui = useUi()
const { t } = useI18n()
const { busy, act } = useAct()
const what = computed(() => ui.playlisting)
const open = computed({ get: () => !!what.value, set: (o) => { if (!o) ui.playlisting = null } })
const list = ref<Playlist[] | null>(null)
const error = shallowRef<unknown>(null)
const old = ref(false)
const name = ref('')
async function load() {
  const w = what.value
  list.value = null
  error.value = null
  name.value = ''
  if (!w) return
  try { const all = await api.get<Playlist[]>('/playlists'); if (what.value === w) list.value = all.filter(p => p.mine || p.canEdit) }
  catch (e) { if (e instanceof ApiFailure && e.status === 404) old.value = true; else error.value = e }
}
watch(what, load)
function done(p: Playlist) {
  ui.playlisting = null
  usePicked().stop()
  ui.toast(t('pl.added', { name: p.title }), { action: t('pl.open'), onAction: () => { navigateTo(`/playlist/${p.id}`) } })
}
const put = (p: Playlist) => act(async () => { await api.post(`/playlists/${p.id}/items`, what.value!.items); done(p) })
const add = () => act(async () => done(await api.post<Playlist>('/playlists', { title: name.value.trim(), items: what.value!.items })))
</script>

<template>
  <Modal v-model:open="open" :title="$t('pl.putTitle', { title: what?.title })">
    <p v-if="old" class="state__text">{{ $t('pl.old') }}</p>
    <ErrorBlock v-else-if="error" :error="error" @retry="load" />
    <div v-else-if="!list" class="grid gap-3"><div v-for="n in 3" :key="n" class="sk h-12" /></div>
    <template v-else>
      <div v-if="list.length" class="lines mb-5"><button v-for="p in list" :key="p.id" type="button" class="line line--btn min-h-14! py-2!" :disabled="busy" @click="put(p)"><span class="line__main"><span class="line__name">{{ p.title }}</span><span class="line__meta"><Dots :parts="[$t('pl.count', p.count), p.shared ? $t('pl.shared') : null]" /></span></span><Ic n="ph:plus" class="text-xl text-fg-3" /></button></div>
      <form class="flex gap-2" @submit.prevent="add"><input v-model="name" class="input" maxlength="100" :placeholder="$t('pl.new')" :aria-label="$t('pl.new')"><button class="btn btn--ghost" :disabled="busy || !name.trim()">{{ $t('coll.create') }}</button></form>
    </template>
  </Modal>
</template>

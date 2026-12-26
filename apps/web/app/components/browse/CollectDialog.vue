<script setup lang="ts">
import type { Collection } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// «В подборку»: отметки у своих подборок и новая — тут же
const ui = useUi()
const auth = useAuth()
const { t } = useI18n()
const { busy, act } = useAct()
const card = computed(() => ui.collecting)
const open = computed({ get: () => !!card.value, set: (o) => { if (!o) ui.collecting = null } })
const list = ref<Collection[] | null>(null)
const error = shallowRef<unknown>(null)
const name = ref('')
async function load() {
  const c = card.value
  list.value = null
  error.value = null
  name.value = ''
  if (!c) return
  try {
    const all = await api.get<Collection[]>('/collections', { title: c.ids ? undefined : c.id })
    if (card.value === c) list.value = all.filter(x => x.mine || (x.shared && auth.isAdmin))
  }
  catch (e) { error.value = e }
}
watch(card, load)
/** Несколько тайтлов сразу только добавляем: у каждого своя отметка, снимать нечего */
async function put(id: string) {
  const { id: one, ids } = card.value!
  if (!ids) return await api.put(`/collections/${id}/titles/${one}`)
  try { await api.post('/titles/bulk', { ids, action: 'collection', value: id }) }
  catch (e) { if (!(e instanceof ApiFailure) || e.status !== 404) throw e; for (const x of ids) await api.put(`/collections/${id}/titles/${x}`) }
  ui.collecting = null
  usePicked().stop()
}
const toggle = (c: Collection) => act(async () => {
  if (card.value!.ids) { await put(c.id); ui.toast(t('pick.done')); return }
  const path = `/collections/${c.id}/titles/${card.value!.id}`
  await (c.has ? api.del(path) : api.put(path))
  c.has = !c.has
  c.count += c.has ? 1 : -1
})
const add = () => act(async () => {
  const made = await api.post<Collection>('/collections', { title: name.value.trim() })
  await put(made.id)
  list.value = [{ ...made, has: true, count: 1 }, ...list.value ?? []]
  name.value = ''
}, t('coll.created'))
</script>

<template>
  <Modal v-model:open="open" :title="$t('coll.putTitle', { title: card?.title })">
    <ErrorBlock v-if="error" :error="error" @retry="load" />
    <div v-else-if="!list" class="grid gap-3"><div v-for="n in 3" :key="n" class="sk h-12" /></div>
    <template v-else>
      <div v-if="list.length" class="lines mb-5"><button v-for="c in list" :key="c.id" type="button" class="line line--btn min-h-14! py-2!" :role="card?.ids ? undefined : 'checkbox'" :aria-checked="card?.ids ? undefined : !!c.has" :disabled="busy" @click="toggle(c)"><span class="line__main"><span class="line__name">{{ c.title }}</span><span class="line__meta"><Dots :parts="[$t('n.titles', c.count), c.shared ? $t('coll.shared') : null]" /></span></span><Ic v-if="c.has" n="ph:check" class="text-xl text-amber" /></button></div>
      <form class="flex gap-2" @submit.prevent="add"><input v-model="name" class="input" maxlength="100" :placeholder="$t('coll.new')" :aria-label="$t('coll.new')"><button class="btn btn--ghost" :disabled="busy || !name.trim()">{{ $t('coll.create') }}</button></form>
    </template>
  </Modal>
</template>

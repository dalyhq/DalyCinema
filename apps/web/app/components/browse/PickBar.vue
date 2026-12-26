<script setup lang="ts">
import type { AdminBulkAction, BulkAction, BulkDone } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// Выделено несколько: что с ними сделать. Полоса снизу, чтобы сетка не прыгала
const props = defineProps<{ total: number | null, all: () => Promise<string[]> }>()
const emit = defineEmits<{ changed: [] }>()
const picked = usePicked()
const ui = useUi()
const auth = useAuth()
const { t } = useI18n()
const { busy, act } = useAct()
const ids = computed(() => [...picked.ids])
const n = computed(() => ids.value.length)
const tagging = ref(false)
const deleting = ref(false)
const tag = ref('')
async function ask(action: BulkAction): Promise<BulkDone> {
  try { return await api.post<BulkDone>('/titles/bulk', { ids: ids.value, action }) }
  catch (e) {
    // Старый сервер: то же самое по одному
    if (!(e instanceof ApiFailure) || e.status !== 404) throw e
    for (const id of ids.value) await (action === 'list' ? api.put(`/titles/${id}/list`) : api.put(`/titles/${id}/watched`, { watched: action === 'watched' }))
    return { done: n.value, skipped: [] }
  }
}
function said(r: BulkDone | undefined) { if (r?.skipped.length) ui.toast(t('pick.skipped', { n: r.skipped.length, why: r.skipped[0]!.reason }), { long: true }) }
const run = (action: 'list' | 'watched' | 'unwatched', done: string) => act(async () => {
  said(await ask(action))
  for (const id of ids.value) ui.mark(id, action === 'list' ? { inList: true } : { watched: action === 'watched' })
  picked.stop()
}, done)
const admin = (action: AdminBulkAction, done: string, value?: string[]) => act(async () => {
  said(await api.post<BulkDone>('/admin/titles/bulk', { ids: ids.value, action, value }))
  tagging.value = deleting.value = false
  picked.stop()
  if (action === 'delete') emit('changed')
}, done)
const everything = () => act(async () => { picked.all(n.value === props.total ? [] : await props.all()) })
const name = () => t('n.titles', n.value)
function more(el: Element) {
  ui.openMenu(name(), [
    { icon: 'ph:eye-slash', label: t('act.unwatched'), act: () => run('unwatched', t('pick.done')) },
    ...(auth.isAdmin
      ? [
          { icon: 'ph:arrows-clockwise', label: t('pick.refresh'), act: () => admin('refresh', t('pick.refreshing')) },
          { icon: 'ph:tag', label: t('pick.tags'), act: () => { tag.value = ''; tagging.value = true } },
          { icon: 'ph:trash', label: t('pick.delete'), danger: true, act: () => { deleting.value = true } },
        ]
      : []),
  ], el)
}
onKeyStroke('Escape', () => { if (!document.querySelector('[role="dialog"], [role="menu"]')) picked.stop() })
</script>

<template>
  <div class="pickbar" role="toolbar" :aria-label="$t('pick.title')">
    <button type="button" class="icon-btn" :aria-label="$t('act.cancel')" @click="picked.stop()"><Ic n="ph:x" /></button>
    <span class="pickbar__n" aria-live="polite">{{ n ? $t('pick.n', { n }) : $t('pick.none') }}</span>
    <button v-if="total" type="button" class="btn btn--text" :disabled="busy" @click="everything">{{ n === total ? $t('pick.nobody') : $t('pick.all', { n: total }) }}</button>
    <div class="pickbar__acts">
      <button type="button" class="pickbar__act" :disabled="busy || !n" @click="run('list', $t('pick.listed'))"><Ic n="ph:plus" /><span>{{ $t('pick.list') }}</span></button>
      <button type="button" class="pickbar__act" :disabled="busy || !n" @click="run('watched', $t('pick.done'))"><Ic n="ph:check-circle" /><span>{{ $t('title.watched') }}</span></button>
      <button type="button" class="pickbar__act" :disabled="busy || !n" @click="ui.playlisting = { title: name(), items: ids.map(titleId => ({ titleId })) }"><Ic n="ph:playlist" /><span>{{ $t('pick.playlist') }}</span></button>
      <button type="button" class="pickbar__act" :disabled="busy || !n" @click="ui.collecting = { id: ids[0]!, title: name(), ids }"><Ic n="ph:folder-plus" /><span>{{ $t('pick.collection') }}</span></button>
      <button type="button" class="pickbar__act" :disabled="busy || !n" aria-haspopup="menu" @click="more($event.currentTarget as Element)"><Ic n="ph:dots-three" /><span>{{ $t('pick.more') }}</span></button>
    </div>
  </div>
  <Modal v-model:open="tagging" :title="$t('pick.tagsTitle', { what: name() })">
    <form class="form" @submit.prevent="admin('addTags', $t('pick.done'), tag.split(',').map(x => x.trim()).filter(Boolean))"><label class="field"><span class="field__label">{{ $t('pick.tagsHint') }}</span><input v-model="tag" class="input" maxlength="200" autofocus></label><div class="form__actions"><button class="btn btn--play" :disabled="busy || !tag.trim()">{{ $t('pick.add') }}</button></div></form>
  </Modal>
  <Confirm v-model:open="deleting" :title="$t('pick.deleteTitle', { what: name() })" :text="$t('pick.deleteText')" :action="$t('pick.delete')" :busy="busy" @confirm="admin('delete', $t('pick.deleted'))" />
</template>

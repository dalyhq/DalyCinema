<script setup lang="ts">
import type { Playlist } from '~/api/types'
import { api } from '~/api/client'
// Новый плейлист или правка: название, кому виден и кто может менять
const props = defineProps<{ playlist?: Playlist | null }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ saved: [p: Playlist] }>()
const { busy, act } = useAct()
const form = reactive({ title: '', description: '', shared: false, editorIds: [] as string[] })
watch(open, (o) => { const p = props.playlist; if (o) Object.assign(form, { title: p?.title ?? '', description: p?.description ?? '', shared: p?.shared ?? false, editorIds: p?.editors.map(e => e.id) ?? [] }) }, { immediate: true })
const owner = computed(() => props.playlist?.mine !== false)
const { data: people } = useLoad(async () => (open.value && owner.value ? await api.get<{ id: string, name: string }[]>('/playlists/people').catch(() => []) : []), [open])
const toggle = (id: string) => { form.editorIds = form.editorIds.includes(id) ? form.editorIds.filter(x => x !== id) : [...form.editorIds, id] }
const save = () => act(async () => {
  const p = props.playlist
  // Кому виден и кто правит, решает только владелец
  const body = { title: form.title.trim(), description: form.description.trim() || null, ...(owner.value && { shared: form.shared, ...((p || form.editorIds.length) && { editorIds: form.shared ? form.editorIds : [] }) }) }
  const saved = p ? await api.patch<Playlist>(`/playlists/${p.id}`, body) : await api.post<Playlist>('/playlists', body)
  open.value = false
  emit('saved', saved)
})
</script>

<template>
  <Modal v-model:open="open" :title="$t(playlist ? 'pl.edit' : 'pl.new')">
    <form class="form" @submit.prevent="save">
      <label class="field"><span class="field__label">{{ $t('admin.libName') }}</span><input v-model="form.title" class="input" maxlength="100" required></label>
      <label class="field"><span class="field__label">{{ $t('admin.f.overview') }}</span><textarea v-model="form.description" class="input min-h-20!" maxlength="500" /></label>
      <template v-if="owner">
        <div class="line border-0! p-0!"><span class="line__main"><span class="line__name">{{ $t('coll.share') }}</span><span class="line__meta">{{ $t('pl.shareNote') }}</span></span><Toggle v-model="form.shared" :label="$t('coll.share')" /></div>
        <div v-if="form.shared && people?.length" class="field"><span class="field__label">{{ $t('pl.editors') }}</span><div class="chips"><button v-for="p in people" :key="p.id" type="button" class="chip" :class="{ 'chip--on': form.editorIds.includes(p.id) }" :aria-pressed="form.editorIds.includes(p.id)" @click="toggle(p.id)">{{ p.name }}<Ic v-if="form.editorIds.includes(p.id)" n="ph:check" /></button></div></div>
      </template>
      <div class="form__actions"><button class="btn btn--play" :disabled="busy || !form.title.trim()">{{ $t(playlist ? 'act.save' : 'coll.create') }}</button></div>
    </form>
  </Modal>
</template>

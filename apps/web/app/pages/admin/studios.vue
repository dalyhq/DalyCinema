<script setup lang="ts">
import type { Studio } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const ui = useUi()
const { data, error, reload } = useLoad(() => api.get<Studio[]>('/admin/studios'))
const { busy, act } = useAct()
const q = ref('')
const list = computed(() => (data.value ?? []).filter(s => [s.name, ...s.aliases].some(n => n.toLowerCase().includes(q.value.trim().toLowerCase()))))
const cur = shallowRef<Studio | null>(null)
const mode = ref<'edit' | 'merge'>('edit')
const open = computed({ get: () => !!cur.value, set: (o) => { if (!o) cur.value = null } })
const name = ref('')
const aliases = ref('')
const into = ref('')
function start(s: Studio, m: 'edit' | 'merge') { cur.value = s; mode.value = m; name.value = s.name; aliases.value = s.aliases.join(', '); into.value = '' }
const save = () => act(async () => {
  if (mode.value === 'edit') await api.patch(`/admin/studios/${cur.value!.id}`, { name: name.value.trim(), aliases: aliases.value.split(',').map(a => a.trim()).filter(Boolean) })
  else await api.post(`/admin/studios/${cur.value!.id}/merge`, { into: into.value })
  cur.value = null
  await reload()
}, t('admin.saved'))
const menu = (s: Studio, el: Element) => ui.openMenu(s.name, [{ icon: 'ph:pencil-simple', label: t('act.edit'), act: () => start(s, 'edit') }, { icon: 'ph:arrows-merge', label: t('admin.merge'), act: () => start(s, 'merge') }], el)
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('admin.studios') }}</h1><div v-if="data?.length" class="page__end"><input v-model="q" class="input input--sm w-56!" type="search" :placeholder="$t('admin.find')" :aria-label="$t('admin.find')"></div></div>
    <p class="sect__lead">{{ $t('admin.studiosNote') }}</p>
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <StateBlock v-else-if="data && !data.length" icon="ph:microphone" :title="$t('admin.noStudios')" :text="$t('settings.noStudios')" />
    <div v-else class="lines"><div v-for="s in list" :key="s.id" class="line"><span class="line__main"><span class="line__name">{{ s.name }}</span><span class="line__meta"><Dots :parts="[$t('n.tracks', s.trackCount), s.aliases.join(', ')]" /></span></span><button type="button" class="icon-btn" :aria-label="$t('act.moreTitle', { title: s.name })" @click="menu(s, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></div></div>
    <Modal v-model:open="open" :title="mode === 'edit' ? $t('admin.studioEdit') : $t('admin.mergeTitle', { name: cur?.name })">
      <form class="form" @submit.prevent="save">
        <template v-if="mode === 'edit'"><label class="field"><span class="field__label">{{ $t('admin.libName') }}</span><input v-model="name" class="input" required></label><label class="field"><span class="field__label">{{ $t('admin.aliases') }}</span><input v-model="aliases" class="input"><span class="field__hint">{{ $t('admin.aliasesNote') }}</span></label></template>
        <template v-else><p class="field__hint">{{ $t('admin.mergeNote', { name: cur?.name }) }}</p><Pick v-model="into" wide :label="$t('admin.merge')" :options="[{ value: '', label: $t('admin.mergePick') }, ...(data ?? []).filter(s => s.id !== cur?.id).map(s => ({ value: s.id, label: s.name }))]" /></template>
        <div class="form__actions"><button class="btn btn--play" :disabled="busy || (mode === 'merge' ? !into : !name.trim())">{{ $t(mode === 'edit' ? 'act.save' : 'admin.merge') }}</button></div>
      </form>
    </Modal>
  </div>
</template>

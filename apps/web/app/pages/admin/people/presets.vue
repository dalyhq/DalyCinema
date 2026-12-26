<script setup lang="ts">
import type { Preset } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const { t } = useI18n()
const ui = useUi()
const { data, error, reload } = usePresets()
const { busy, act } = useAct()
const open = ref(false)
const editing = shallowRef<Preset | null>(null)
const name = ref('')
const access = ref(accessOf({}))
/** Название занято: говорим у самого поля */
const taken = ref('')
watch(name, () => { taken.value = '' })
const field = useTemplateRef<HTMLInputElement>('field')
const fmt = useFmt()
function edit(p?: Preset) { editing.value = p ?? null; name.value = p?.name ?? ''; access.value = accessOf(p ?? {}); taken.value = ''; open.value = true }
const tweak = async (x: Partial<Access>) => { access.value = { ...access.value, ...x } }
const save = () => act(async () => {
  const body = { name: name.value.trim(), ...access.value }
  try {
    if (editing.value) await api.patch(`/admin/presets/${editing.value.id}`, body)
    else await api.post('/admin/presets', body)
  }
  catch (e) {
    if (!(e instanceof ApiFailure && (e.code === 'name_taken' || e.field === 'name'))) throw e
    taken.value = fmt.error(e)
    field.value?.focus()
    field.value?.scrollIntoView({ block: 'center' })
    return
  }
  open.value = false
  await reload()
  ui.toast(t('admin.saved'))
})
// Набор — заготовка: людей его удаление не задевает, поэтому не спрашиваем, а даём вернуть
const remove = (p: Preset) => act(async () => {
  await api.del(`/admin/presets/${p.id}`)
  await reload()
  ui.toast(t('pst.removed', { name: p.name }), { action: t('act.undo'), onAction: () => act(async () => { await api.post('/admin/presets', { name: p.name, ...accessOf(p) }); await reload() }) })
})
const facts = useAccessFacts()
const menu = (p: Preset, el: Element) => ui.openMenu(p.name, [{ icon: 'ph:pencil-simple', label: t('act.edit'), act: () => edit(p) }, ...(p.builtin ? [] : [{ icon: 'ph:trash', label: t('act.delete'), danger: true, act: () => remove(p) }])], el)
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.presets') }}</h1><div class="page__end"><button type="button" class="btn btn--ghost btn--sm" @click="edit()"><Ic n="ph:plus" /><span>{{ $t('pst.act') }}</span></button></div></div>
    <p class="sect__lead">{{ $t('pst.lead') }}</p>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <div v-else class="lines"><div v-for="p in data ?? []" :key="p.id" class="line"><button type="button" class="line__main line--btn" @click="edit(p)"><span class="line__name">{{ p.name }}</span><span class="line__meta"><Dots :parts="facts(p)" /></span></button><button type="button" class="icon-btn" :aria-label="$t('act.moreTitle', { title: p.name })" @click="menu(p, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></div></div>
    <Modal v-model:open="open" :title="$t(editing ? 'pst.edit' : 'pst.new')"><form class="form" @submit.prevent="save"><label class="field"><span class="field__label">{{ $t('admin.libName') }}</span><input ref="field" v-model="name" class="input" maxlength="60" :aria-invalid="!!taken" required><span v-if="taken" class="err" role="alert">{{ taken }}</span></label><AccessFields :value="access" :apply="tweak" quiet /><div class="form__actions"><button class="btn btn--play" :disabled="busy || !name.trim()">{{ $t('act.save') }}</button></div></form></Modal>
  </div>
</template>

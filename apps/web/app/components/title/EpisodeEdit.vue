<script setup lang="ts">
import type { Episode } from '~/api/types'
import { api } from '~/api/client'
const props = defineProps<{ e: Episode | null }>()
const emit = defineEmits<{ close: [], saved: [] }>()
const { t } = useI18n()
const { busy, act } = useAct()
const open = computed({ get: () => !!props.e, set: (o) => { if (!o) emit('close') } })
const form = reactive({ title: '', overview: '', airDate: '', season: 1, number: 1 })
watch(() => props.e, (e) => { if (e) Object.assign(form, { title: e.title ?? '', overview: e.overview ?? '', airDate: e.airDate?.slice(0, 10) ?? '', season: e.season, number: e.number }) })
async function save() {
  const e = props.e!
  const all = { title: form.title.trim() || null, overview: form.overview.trim() || null, airDate: form.airDate || null, season: form.season, number: form.number }
  const old = { title: e.title ?? null, overview: e.overview ?? null, airDate: e.airDate?.slice(0, 10) ?? null, season: e.season, number: e.number }
  // Уходит только изменённое: присланное закрепляется
  const body = Object.fromEntries(Object.entries(all).filter(([k, v]) => v !== old[k as keyof typeof old]))
  if (!Object.keys(body).length || await act(() => api.patch(`/admin/episodes/${e.id}`, body), t('admin.saved'))) { emit('close'); if (Object.keys(body).length) emit('saved') }
}
</script>

<template>
  <Modal v-model:open="open" :title="$t('edit.episode')">
    <form class="form" @submit.prevent="save">
      <label class="field"><span class="field__label">{{ $t('admin.f.title') }}</span><input v-model="form.title" class="input"></label>
      <label class="field"><span class="field__label">{{ $t('admin.f.overview') }}</span><textarea v-model="form.overview" class="input" /></label>
      <div class="form__row form__row--3"><label class="field"><span class="field__label">{{ $t('title.season') }}</span><input v-model.number="form.season" class="input" type="number" min="0" required></label><label class="field"><span class="field__label">{{ $t('admin.episode') }}</span><input v-model.number="form.number" class="input" type="number" min="0" required></label><label class="field"><span class="field__label">{{ $t('edit.f.airDate') }}</span><input v-model="form.airDate" class="input" type="date"></label></div>
      <div class="form__actions"><button class="btn btn--play" :disabled="busy">{{ $t('act.save') }}</button></div>
    </form>
  </Modal>
</template>

<script setup lang="ts">
import type { PersonDetail } from '~/api/types'
import { api } from '~/api/client'
const id = useRoute().params.id as string
const { data, error, reload } = useLoad(() => api.get<PersonDetail>(`/people/${id}`))
const ui = useUi()
const { t } = useI18n()
const { act } = useAct()
async function love() {
  const p = data.value!
  const v = !p.favorite
  data.value = { ...p, favorite: v }
  if (await act(() => api.put(`/people/${encodeURIComponent(id)}/favorite`, { value: v }))) ui.toast(t(v ? 'love.added' : 'love.removed', { title: p.name }))
  else data.value = { ...data.value!, favorite: !v }
}
useHead({ title: () => data.value?.name ?? '' })
</script>

<template>
  <div class="page--plain">
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <template v-else-if="data">
      <div class="who"><img v-if="data.photo" class="who__img" :src="imgUrl(data.photo, 320)" alt=""><span v-else class="who__img" aria-hidden="true">{{ initials(data.name) }}</span><div><h1 class="page__title">{{ data.name }}</h1><p v-if="data.bio" class="who__bio">{{ data.bio }}</p><button v-if="data.favorite !== undefined" type="button" class="btn btn--ghost btn--sm mt-3" :class="{ 'is-on': data.favorite }" :aria-pressed="data.favorite" @click="love"><Ic :n="data.favorite ? 'ph:heart-fill' : 'ph:heart'" /><span>{{ $t(data.favorite ? 'love.is' : 'love.add') }}</span></button></div></div>
      <h2 class="sect__title mb-3">{{ $t('person.titles') }}</h2>
      <div class="grid-posters"><TitleTile v-for="x in data.titles" :key="x.id" :t="x" /></div>
    </template>
    <div v-else class="who" aria-busy="true"><div class="sk who__img" /><div class="sk h-10 w-64" /></div>
  </div>
</template>

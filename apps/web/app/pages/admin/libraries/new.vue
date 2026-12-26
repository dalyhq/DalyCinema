<script setup lang="ts">
import type { Library } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const { busy, act } = useAct()
const { data: others } = useLoad(() => api.get<Library[]>('/admin/libraries'))
const form = reactive({ name: t('admin.kind.movies'), kind: 'movies' as Library['kind'], paths: [] as string[] })
const named = ref(false)
watch(() => form.kind, (k) => { if (!named.value) form.name = t(`admin.kind.${k}`) })
const picking = ref(true)
const taken = computed(() => [...form.paths, ...(others.value ?? []).flatMap(libraryPaths)])
/** Несколько папок умеет только новый сервер: он отдаёт их и у прежних медиатек */
const several = computed(() => !others.value?.length || others.value.some(l => l.paths))
const problem = ref<{ field: string, text: string } | null>(null)
function pick(path: string) { form.paths.push(path); picking.value = false; problem.value = null }
const save = () => act(async () => {
  problem.value = null
  try {
    const l = await api.post<Library>('/admin/libraries', { name: form.name.trim(), kind: form.kind, path: form.paths[0], paths: form.paths })
    if (!l.scanning) await api.post(`/admin/libraries/${l.id}/scan`)
    await navigateTo(`/admin/libraries/${l.id}`)
  }
  catch (e) {
    if (e instanceof ApiFailure && e.status < 500) problem.value = { field: e.field === 'name' ? 'name' : 'paths', text: fmt.error(e) }
    throw e
  }
}, t('admin.libAdded'))

</script>

<template>
  <div>
    <header class="subhead"><NuxtLink class="icon-btn -ml-3" to="/admin/libraries" :aria-label="$t('act.back')"><Ic n="ph:arrow-left" /></NuxtLink><h1 class="page__title page__title--keep">{{ $t('admin.libNew') }}</h1></header>
    <form class="form max-w-[640px]" @submit.prevent="save">
      <div class="field"><span class="field__label">{{ $t('admin.libKind') }}</span><div class="chips" role="radiogroup" :aria-label="$t('admin.libKind')"><button v-for="k in (['movies', 'series', 'anime'] as const)" :key="k" type="button" role="radio" class="chip" :aria-checked="form.kind === k" :aria-pressed="form.kind === k" @click="form.kind = k"><Ic :n="LIBRARY_ICONS[k]" />{{ $t(`admin.kind.${k}`) }}</button></div><span class="field__hint">{{ $t(`lib.kindNote.${form.kind}`) }}</span></div>
      <label class="field"><span class="field__label">{{ $t('admin.libName') }}</span><input v-model="form.name" class="input" required maxlength="80" :aria-invalid="problem?.field === 'name'" @input="named = true"><span v-if="problem?.field === 'name'" class="err text-[13px]!" role="alert">{{ problem.text }}</span></label>
      <div class="field"><span class="field__label">{{ $t('lib.folders') }}</span>
        <ul v-if="form.paths.length" class="lines"><li v-for="p in form.paths" :key="p" class="line min-h-[52px]!"><Ic class="line__ic" n="ph:folder" /><span class="line__main line__name wrap-anywhere whitespace-normal!">{{ p }}</span><button type="button" class="icon-btn" :aria-label="$t('settings.remove', { name: p })" @click="form.paths = form.paths.filter(x => x !== p); picking = !form.paths.length || picking"><Ic n="ph:x" /></button></li></ul>
        <FolderPick v-if="picking" :taken="taken" @pick="pick" />
        <div v-else-if="several"><button type="button" class="btn btn--text -ml-3" @click="picking = true"><Ic n="ph:plus" /><span>{{ $t('lib.addFolder') }}</span></button></div>
        <span v-if="problem?.field === 'paths'" class="err text-[13px]!" role="alert">{{ problem.text }}</span></div>
      <div class="form__actions"><button class="btn btn--play" :disabled="busy || !form.name.trim() || !form.paths.length">{{ $t('admin.libAdd') }}</button></div>
      <p class="field__hint">{{ $t('lib.newNote') }}</p>
    </form>
  </div>
</template>

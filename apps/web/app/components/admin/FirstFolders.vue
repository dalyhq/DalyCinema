<script setup lang="ts">
import type { FsListing, Library } from '~/api/types'
import { api } from '~/api/client'
// Первый запуск: где лежит кино. Папки с понятными названиями предлагаем сами
const emit = defineEmits<{ done: [added: number] }>()
const { t } = useI18n()
const fmt = useFmt()
const KINDS = ['movies', 'series', 'anime'] as const
type Kind = typeof KINDS[number]
const paths = reactive<Record<Kind, string>>({ movies: '', series: '', anime: '' })
const picking = ref<Kind | null>(null)
const busy = ref(false)
const problem = ref('')
const taken = computed(() => Object.values(paths).filter(Boolean))
async function guess() {
  const list = (path?: string) => api.get<FsListing>('/admin/fs', { path }).then(r => r.dirs, () => [])
  const roots = await list()
  const all = [...roots, ...(await Promise.all(roots.slice(0, 8).map(r => list(r.path)))).flat()]
  for (const k of KINDS) paths[k] ||= guessFolder(k, all) ?? ''
}
guess()
function pick(path: string) { paths[picking.value!] = path; picking.value = null }
async function save() {
  busy.value = true
  problem.value = ''
  try {
    // Уже добавленное до ошибки второй раз не добавляем
    const have = (await api.get<Library[]>('/admin/libraries')).flatMap(libraryPaths)
    for (const k of KINDS) {
      if (!paths[k] || have.includes(paths[k])) continue
      const l = await api.post<Library>('/admin/libraries', { name: t(`admin.kind.${k}`), kind: k, path: paths[k], paths: [paths[k]] })
      if (!l.scanning) await api.post(`/admin/libraries/${l.id}/scan`)
    }
    emit('done', taken.value.length)
  }
  catch (e) { problem.value = fmt.error(e) }
  busy.value = false
}
</script>

<template>
  <div class="grid gap-4">
    <ul class="lines"><li v-for="k in KINDS" :key="k" class="line"><Ic class="line__ic" :n="LIBRARY_ICONS[k]" /><span class="line__main"><span class="line__name">{{ $t(`admin.kind.${k}`) }}</span><span class="line__meta wrap-anywhere whitespace-normal!">{{ paths[k] || $t('first.noFolder') }}</span></span><button v-if="paths[k]" type="button" class="icon-btn" :aria-label="$t('settings.remove', { name: paths[k] })" @click="paths[k] = ''"><Ic n="ph:x" /></button><button v-else type="button" class="btn btn--text" @click="picking = picking === k ? null : k">{{ $t('first.choose') }}</button></li></ul>
    <FolderPick v-if="picking" :key="picking" :taken="taken" @pick="pick" />
    <p v-if="problem" class="err" role="alert">{{ problem }}</p>
    <button type="button" class="btn justify-center" :class="taken.length ? 'btn--play' : 'btn--ghost'" :disabled="busy" @click="taken.length ? save() : emit('done', 0)">{{ $t(taken.length ? 'first.next' : 'first.later') }}</button>
  </div>
</template>

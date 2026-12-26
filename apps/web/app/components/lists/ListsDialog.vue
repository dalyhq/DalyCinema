<script setup lang="ts">
import type { ListExport, ListImport } from '~/api/types'
import { api } from '~/api/client'
// Перенос списков: ввезти файл или список AniList и вывезти своё. Окно можно закрыть: перенос идёт на сервере
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ done: [] }>()
const { t } = useI18n()
const auth = useAuth()
const { busy, act } = useAct()
const name = ref('')
const over = ref(false)
const input = useTemplateRef<HTMLInputElement>('input')
const { data: job, reload } = useLoad(s => api.get<ListImport | null>('/lists/import', undefined, s))
const { data: counts, reload: recount } = useLoad(s => api.get<ListExport>('/lists/export', undefined, s))
watch(open, (o) => { if (o) { reload(); recount() } })
const going = computed(() => job.value?.state === 'reading' || job.value?.state === 'running')
useIntervalFn(() => { if (open.value && going.value) reload() }, 1200)
watch(() => job.value?.state, (now, was) => { if (now === 'done' && was) { emit('done'); recount() } })
const share = computed(() => (job.value?.total ? job.value.done / job.value.total : 0))
const found = computed(() => [...WATCH_STATUSES, 'none' as const].map(s => ({ s, n: job.value?.statuses[s] ?? 0 })).filter(x => x.n))
/** Всё найденное здесь уже стоит */
const same = computed(() => !!job.value?.total && job.value.known === job.value.total)
const send = (run: () => Promise<unknown>) => act(async () => { await run(); await reload() })
const byName = () => send(() => api.post('/lists/import', { name: name.value }))
function byFile(files?: FileList | null) {
  over.value = false
  const f = files?.[0]
  if (f && !busy.value) send(() => api.upload('/lists/import/file', f, { name: f.name }, 'application/octet-stream'))
}
const start = () => send(() => api.post('/lists/import/start'))
const again = () => send(() => api.del('/lists/import'))
const from = computed(() => (job.value?.source === 'anilist' ? `AniList, ${job.value.name}` : [LIST_SOURCES[job.value!.source], job.value!.name].filter(Boolean).join(', ')))
const LIST_SOURCES = { dalycinema: 'DalyCinema', mal: 'MyAnimeList', letterboxd: 'Letterboxd', imdb: 'IMDb' }
const FILES = [{ id: 'json', name: 'DalyCinema' }, { id: 'mal', name: 'MyAnimeList' }, { id: 'letterboxd', name: 'Letterboxd' }, { id: 'imdb', name: 'IMDb' }] as const
</script>

<template>
  <Modal v-model:open="open" :title="$t('lists.title')">
    <template v-if="!job">
      <section class="sect"><h3 class="sect__title mb-3!">{{ $t('lists.in') }}</h3>
        <div class="form">
          <button type="button" class="drop" :class="{ 'is-over': over }" :disabled="busy" @click="input?.click()" @dragover.prevent="over = true" @dragleave="over = false" @drop.prevent="byFile($event.dataTransfer?.files)"><Ic n="ph:file-arrow-up" /><span class="line__main"><span class="line__name">{{ $t('lists.pick') }}<span class="only-desktop ml-1">{{ $t('lists.drop') }}</span></span><span class="line__meta">{{ $t('lists.kinds') }}</span></span></button>
          <input ref="input" type="file" hidden @change="byFile(input!.files); input!.value = ''">
          <form v-if="auth.catalogsOn" class="field" @submit.prevent="byName">
            <label class="field__label" for="imp-name">{{ $t('lists.byName') }}</label>
            <div class="imp__row"><input id="imp-name" v-model="name" class="input" autocomplete="off" autocapitalize="none" spellcheck="false" maxlength="120" :placeholder="$t('lists.nameHint')"><button class="btn btn--ghost" :disabled="busy || !name.trim()">{{ $t('lists.find') }}</button></div>
          </form>
        </div>
      </section>
      <section v-if="counts" class="sect"><h3 class="sect__title mb-3!">{{ $t('lists.out') }}</h3>
        <div class="lines"><component :is="counts[f.id] ? 'a' : 'div'" v-for="f in FILES" :key="f.id" class="line" :class="counts[f.id] ? 'line--btn' : 'is-off'" :href="counts[f.id] ? `/api/lists/export/${f.id}` : undefined" :download="counts[f.id] ? '' : undefined"><span class="line__main"><span class="line__name">{{ f.name }}</span><span class="line__meta">{{ $t(`lists.for.${f.id}`) }}</span></span><span class="line__meta tabular-nums">{{ counts[f.id] || $t('lists.none') }}</span><Ic v-if="counts[f.id]" n="ph:download-simple" class="line__ic" /></component></div>
      </section>
    </template>
    <div v-else class="form">
      <p class="field__hint wrap-anywhere">{{ from }}</p>
      <div v-if="going" class="imp__go" role="status"><p>{{ $t(job.state === 'reading' ? 'lists.reading' : 'lists.running') }}<template v-if="job.total">: {{ $t('lists.of', { n: job.done, total: job.total }) }}</template></p><ProgressLine :value="share" :label="$t('lists.title')" /><p class="field__hint">{{ $t('lists.close') }}</p></div>
      <p v-else-if="job.state === 'failed'" class="err" role="alert">{{ sentence(job.error ?? t('err.common')) }}</p>
      <template v-else>
        <p class="imp__sum" role="status">{{ job.state === 'done' ? $t('lists.moved', { n: job.result?.moved ?? 0 }) : same ? $t('lists.same') : $t('lists.found', { n: job.total }) }}</p>
        <dl v-if="job.state === 'ready' && !same" class="imp__list"><div v-for="x in found" :key="x.s"><dt>{{ $t(x.s === 'none' ? 'lists.scoreOnly' : `anime.status.${x.s}`) }}</dt><dd>{{ x.n }}</dd></div></dl>
        <p v-if="job.state === 'ready' && job.known && !same" class="field__hint">{{ $t('lists.known', { n: job.known }) }}</p>
        <p v-if="job.state === 'done' && job.result?.kept" class="field__hint">{{ $t('lists.kept', { n: job.result.kept }) }}</p>
        <p v-if="job.state === 'done' && job.result?.lost" class="field__hint">{{ $t('lists.lost', { n: job.result.lost }) }}</p>
        <details v-if="job.missing.length" class="fold"><summary>{{ $t('lists.missing', { n: job.missing.length }) }}<Ic n="ph:caret-down" /></summary><ul class="imp__missing"><li v-for="(m, i) in job.missing" :key="i">{{ m }}</li></ul></details>
      </template>
      <div class="form__actions">
        <button v-if="job.state === 'ready' && !same && job.total" type="button" class="btn btn--play" :disabled="busy" @click="start">{{ $t('lists.start') }}</button>
        <button v-if="job.state === 'done'" type="button" class="btn btn--play" @click="open = false">{{ $t('lists.ok') }}</button>
        <button type="button" class="btn btn--text first:-ml-2.5" :disabled="busy" @click="again">{{ $t(going ? 'lists.stop' : 'lists.other') }}</button>
      </div>
    </div>
  </Modal>
</template>

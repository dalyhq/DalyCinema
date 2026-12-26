<script setup lang="ts">
import type { Download, DownloadFile, DownloadRequest, Library } from '~/api/types'
import { api } from '~/api/client'
// Два шага: источник → какие файлы, смотреть их или скачать
const props = defineProps<{ source?: string }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ added: [d: Download] }>()
const fmt = useFmt()
const text = ref('')
const found = shallowRef<{ name: string, infoHash: string, files: DownloadFile[] } | null>(null)
const picked = ref<Set<number>>(new Set())
const libs = shallowRef<Pick<Library, 'id' | 'name' | 'kind'>[]>([])
const lib = useLocalStorage('dc_dl_library', '')
const error = ref('')
const busy = ref(false)
async function run(fn: () => Promise<void>) { busy.value = true; error.value = ''; try { await fn() } catch (e) { error.value = fmt.error(e) } busy.value = false }
const inspect = () => run(async () => {
  found.value = await api.post('/downloads/inspect', { source: text.value.trim() })
  const video = found.value!.files.filter(f => f.video)
  picked.value = new Set((video.length ? found.value!.files.filter(f => f.selected) : found.value!.files).map(f => f.index))
})
const add = (keep: boolean) => run(async () => {
  const body: DownloadRequest = { source: text.value.trim(), libraryId: lib.value || undefined, files: [...picked.value], keep }
  const d = await api.post<Download>('/downloads', body)
  emit('added', d)
  open.value = false
  if (!keep && d.titleId) await navigateTo(`/title/${d.titleId}`)
})
watch(open, async (o) => {
  if (!o) return
  text.value = props.source ?? ''
  found.value = null
  error.value = ''
  libs.value = await api.get<Library[]>('/libraries').catch(() => [])
  if (!libs.value.some(l => l.id === lib.value)) lib.value = ''
  if (props.source) inspect()
}, { immediate: true })
async function file(e: Event) {
  const f = (e.target as HTMLInputElement).files?.[0]
  if (!f) return
  const raw = new Uint8Array(await f.arrayBuffer())
  let s = ''
  for (let i = 0; i < raw.length; i += 8192) s += String.fromCharCode(...raw.subarray(i, i + 8192))
  text.value = btoa(s)
  await inspect()
}
const size = computed(() => found.value?.files.filter(f => picked.value.has(f.index)).reduce((a, f) => a + f.sizeBytes, 0) ?? 0)
const toggle = (i: number) => { const n = new Set(picked.value); if (!n.delete(i)) n.add(i); picked.value = n }
const all = computed(() => picked.value.size === found.value?.files.length)
</script>

<template>
  <Modal v-model:open="open" :title="found?.name ?? $t('dl.add')">
    <form v-if="!found" class="form" @submit.prevent="inspect">
      <label class="field"><span class="field__label">{{ $t('dl.source') }}</span><input v-model="text" class="input" placeholder="magnet:?xt=…" autocomplete="off" spellcheck="false" :disabled="busy"></label>
      <p v-if="error" class="err" role="alert">{{ error }}</p><p v-else-if="busy" class="field__hint">{{ $t('dl.inspecting') }}</p><p v-else class="field__hint">{{ $t('dl.rights') }}</p>
      <div class="form__actions"><button class="btn btn--play" :disabled="busy || !text.trim()">{{ $t('dl.next') }}</button><label class="btn btn--ghost cursor-pointer"><Ic n="ph:file-arrow-up" /><span>{{ $t('dl.file') }}</span><input type="file" accept=".torrent,application/x-bittorrent" class="sr-only" :disabled="busy" @change="file"></label></div>
    </form>
    <form v-else class="form" @submit.prevent="add(true)">
      <div class="files"><label class="file"><input type="checkbox" :checked="all" @change="picked = new Set(all ? [] : found.files.map(f => f.index))"><span class="text-fg-3">{{ $t('dl.allFiles') }}</span><em>{{ fmt.size(size) }}</em></label><label v-for="f in found.files" :key="f.index" class="file"><input type="checkbox" :checked="picked.has(f.index)" @change="toggle(f.index)"><span>{{ f.path }}</span><em>{{ fmt.size(f.sizeBytes) }}</em></label></div>
      <div class="field"><span class="field__label">{{ $t('dl.library') }}</span><Pick v-if="libs.length" v-model="lib" wide :label="$t('dl.library')" :options="[{ value: '', label: $t('dl.anyLibrary') }, ...libs.map(l => ({ value: l.id, label: l.name }))]" /><p v-else class="err">{{ $t('dl.noLibrary') }}</p></div>
      <p v-if="error" class="err" role="alert">{{ error }}</p>
      <p v-else class="field__hint">{{ $t('dl.watchNote') }}</p>
      <div class="form__actions"><button class="btn btn--play" :disabled="busy || !picked.size || !libs.length"><Ic n="ph:download-simple" /><span>{{ $t('dl.start') }}</span></button><button type="button" class="btn btn--ghost" :disabled="busy || !picked.size || !libs.length" @click="add(false)"><Ic n="ph:play" /><span>{{ $t('act.watch') }}</span></button></div>
    </form>
  </Modal>
</template>

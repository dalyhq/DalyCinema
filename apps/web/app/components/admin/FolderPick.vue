<script setup lang="ts">
import type { FsListing } from '~/api/types'
import { api } from '~/api/client'
// Папка на сервере: заходим внутрь, выбираем ту, что открыта
const props = defineProps<{ taken: string[], busy?: boolean }>()
const emit = defineEmits<{ pick: [path: string] }>()
const fmt = useFmt()
const fs = shallowRef<FsListing | null>(null)
const problem = ref('')
const loading = ref(false)
async function go(path = '') {
  problem.value = ''
  loading.value = true
  try { fs.value = await api.get<FsListing>('/admin/fs', { path }) }
  catch (e) { problem.value = fmt.error(e) }
  loading.value = false
}
go()
const clash = computed(() => (fs.value?.path ? pathClash(fs.value.path, props.taken) : undefined))
defineExpose({ go })
</script>

<template>
  <div class="folder">
    <p class="folder__now" aria-live="polite"><Ic :n="loading ? 'ph:circle-notch' : 'ph:folder-open'" :class="{ spin: loading }" /><span>{{ fs?.path || $t('lib.root') }}</span></p>
    <div v-if="fs" class="files"><button v-if="fs.path" type="button" class="file w-full text-left" @click="go(fs.parent ?? '')"><Ic n="ph:arrow-elbow-left-up" /><span>{{ $t('admin.up') }}</span></button><button v-for="d in fs.dirs" :key="d.path" type="button" class="file w-full text-left" @click="go(d.path)"><Ic n="ph:folder" class="text-fg-3" /><span>{{ d.name }}</span><Ic n="ph:caret-right" class="text-fg-4" /></button><p v-if="!fs.dirs.length" class="file cursor-default text-fg-3">{{ $t('admin.noDirs') }}</p></div>
    <p v-if="problem" class="err" role="alert">{{ problem }}</p>
    <p v-if="clash" class="field__hint">{{ $t(clash === fs!.path ? 'lib.already' : 'lib.clash', { path: clash }) }}</p>
    <div><button type="button" class="btn btn--ghost" :disabled="busy || loading || !fs?.path || !!clash" @click="emit('pick', fs!.path)"><Ic n="ph:check" /><span>{{ $t('lib.take') }}</span></button></div>
  </div>
</template>

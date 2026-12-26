<script setup lang="ts">
import type { Plugin, PluginOffer } from '~/api/types'
import { api } from '~/api/client'
// Установка и обновление: откуда взять → что внутри и на что согласны. Из каталога сразу второе
const props = defineProps<{ from?: { url: string, sha256: string, name: string } | null, /** ключи плагинов, которым открыли домашнюю сеть */ homes: string[] }>()
const emit = defineEmits<{ done: [plugin: Plugin, updated: boolean] }>()
const open = defineModel<boolean>('open', { required: true })
const { t } = useI18n()
const fmt = useFmt()
const MAX = 20 * 1024 ** 2
const url = ref('')
const input = useTemplateRef<HTMLInputElement>('input')
const field = useTemplateRef<HTMLInputElement>('field')
const offer = shallowRef<PluginOffer | null>(null)
const busy = ref(false)
const problem = ref('')
let turn = 0

async function run<T>(fn: () => Promise<T>): Promise<T | undefined> {
  const own = ++turn
  busy.value = true
  problem.value = ''
  try { const r = await fn(); return own === turn ? r : undefined }
  catch (e) { if (own === turn) problem.value = fmt.error(e) }
  finally { if (own === turn) busy.value = false }
}
const look = async (get: () => Promise<PluginOffer>) => { offer.value = await run(get) ?? null }
const byUrl = () => look(() => api.post<PluginOffer>('/admin/plugins/inspect', { url: url.value.trim() }))
const byCatalog = () => look(() => api.post<PluginOffer>('/admin/plugins/inspect', { url: props.from!.url, sha256: props.from!.sha256 }))
function byFile(e: Event) {
  const el = e.target as HTMLInputElement
  const file = el.files?.[0]
  el.value = ''
  if (!file) return
  if (!/\.wasm$/i.test(file.name)) problem.value = t('plugin.notWasm')
  else if (file.size > MAX) problem.value = t('plugin.big')
  else look(() => api.upload<PluginOffer>('/admin/plugins/inspect', file, undefined, 'application/wasm'))
}
const install = async () => {
  const made = await run(() => api.post<Plugin>('/admin/plugins', { token: offer.value!.token }))
  if (!made) return
  const updated = !!offer.value!.replaces
  open.value = false
  emit('done', made, updated)
}
watch(open, (o) => {
  turn++
  busy.value = false
  problem.value = url.value = ''
  offer.value = null
  if (o && props.from) byCatalog()
  // На телефоне клавиатура сразу закрыла бы второй путь — файл
  else if (o && matchMedia('(pointer: fine)').matches) setTimeout(() => field.value?.focus())
}, { immediate: true })
/** Новые адреса и доступы важны при обновлении: при первой установке новые все */
const asksMore = computed(() => !!offer.value?.replaces && (offer.value.newHosts.length > 0 || !!offer.value.newAccess?.length))
const title = computed(() => {
  const name = offer.value?.name ?? props.from?.name
  return name ? t(offer.value?.replaces ? 'plugin.updateQ' : 'plugin.installQ', { name }) : t('plugin.add')
})
</script>

<template>
  <Modal v-model:open="open" :title="title">
    <div v-if="offer" class="form">
      <div class="plugabout"><PluginIcon :icon="offer.icon" :ability="mainAbility(offer.provides)" :size="48" /><div class="grid min-w-0 gap-1"><p class="field__hint wrap-anywhere"><Dots :parts="[offer.author, offer.replaces && offer.replaces !== offer.version ? $t('plugin.fromTo', { a: offer.replaces, b: offer.version }) : $t('plugin.version', { v: offer.version }), !!offer.sizeBytes && fmt.size(offer.sizeBytes)]" /><template v-if="webLink(offer.links?.site ?? offer.homepage)"><span class="sep"> · </span><a class="link" :href="webLink(offer.links?.site ?? offer.homepage)!" target="_blank" rel="noopener noreferrer">{{ $t('plugin.site') }}</a></template></p>
        <p class="state__text wrap-anywhere">{{ offer.description }}</p></div></div>
      <details v-if="offer.replaces && offer.changelog" class="fold"><summary>{{ $t('plg.changelog') }}<Ic n="ph:caret-down" /></summary><MdText :text="offer.changelog" /></details>
      <section><h3 class="plug__title">{{ $t('plugin.does') }}</h3><PluginCan :provides="offer.provides" /></section>
      <section><h3 class="plug__title">{{ $t('plg.rights') }}</h3><p v-if="asksMore" class="field__hint">{{ $t('plg.asksMore') }}</p><PluginRights :hosts="offer.hosts" :access="offer.access" :home="!!offer.replaces && homes.includes(offer.key)" :new-hosts="offer.replaces ? offer.newHosts : []" :new-access="offer.replaces ? offer.newAccess : []" /><p class="field__hint mt-2">{{ $t('plg.box') }}</p></section>
      <section><h3 class="plug__title">{{ $t('plugin.sum') }}</h3><p class="plug__sum">{{ offer.sha256 }}</p><p class="field__hint mt-1">{{ $t(from ? 'plugin.sumOk' : 'plugin.sumNote') }}</p></section>
      <p v-if="problem" class="err" role="alert">{{ problem }}</p>
      <div class="form__actions"><button type="button" class="btn btn--play" :disabled="busy" @click="install"><Ic v-if="busy" n="ph:circle-notch" class="spin" /><span>{{ $t(offer.replaces ? 'plugin.update' : 'plugin.install') }}</span></button><button type="button" class="btn btn--text" @click="open = false">{{ $t('act.cancel') }}</button><span v-if="!offer.replaces" class="field__hint">{{ $t('plugin.off') }}</span></div>
    </div>
    <template v-else-if="from">
      <p v-if="!problem" class="state__text flex items-center gap-2" role="status"><Ic n="ph:circle-notch" class="spin" />{{ $t('plugin.reading') }}</p>
      <template v-else><p class="err" role="alert">{{ problem }}</p><div class="form__actions mt-6"><button type="button" class="btn btn--ghost" @click="byCatalog">{{ $t('act.retry') }}</button><button type="button" class="btn btn--text" @click="open = false">{{ $t('act.cancel') }}</button></div></template>
    </template>
    <form v-else class="form" @submit.prevent="byUrl">
      <label class="field"><span class="field__label">{{ $t('plugin.url') }}</span><input ref="field" v-model="url" class="input" type="url" autocomplete="off" spellcheck="false" placeholder="https://example.org/plugin.wasm" :disabled="busy" @input="problem = ''"><span class="field__hint">{{ $t('plugin.urlNote') }}</span></label>
      <p v-if="problem" class="err" role="alert">{{ problem }}</p>
      <div class="form__actions"><button class="btn btn--play" :disabled="busy || !url.trim()"><Ic v-if="busy" n="ph:circle-notch" class="spin" /><span>{{ $t('plugin.next') }}</span></button><button type="button" class="btn btn--ghost" :disabled="busy" @click="input?.click()"><Ic n="ph:upload-simple" /><span>{{ $t('plugin.file') }}</span></button><input ref="input" type="file" accept=".wasm,application/wasm" class="hidden" tabindex="-1" @change="byFile"></div>
    </form>
  </Modal>
</template>

<script setup lang="ts">
import type { MyCatalog, MyPlugin, PluginOffer } from '~/api/types'
import { api } from '~/api/client'
// Каталог для одного человека: выбрать → посмотреть, куда плагин ходит, → поставить себе. Файлом и по адресу ставит только администратор
type One = MyCatalog['plugins'][number]
const props = defineProps<{ /** сразу обновление этого */ update?: string | null }>()
const emit = defineEmits<{ done: [p: MyPlugin] }>()
const open = defineModel<boolean>('open', { required: true })
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const { tagName } = usePluginTags()
const list = shallowRef<One[] | null>(null)
const offer = shallowRef<PluginOffer | null>(null)
const q = ref('')
const busy = ref('')
const problem = ref('')
async function run(key: string, fn: () => Promise<void>) {
  busy.value = key
  problem.value = ''
  try { await fn() }
  catch (e) { problem.value = fmt.error(e) }
  finally { busy.value = '' }
}
const load = () => run('list', async () => { list.value = (await api.get<MyCatalog>('/me/plugins/catalog')).plugins })
const look = (key: string) => run(key, async () => { offer.value = await api.post<PluginOffer>('/me/plugins/inspect', { key }) })
const take = () => run('take', async () => {
  const { token, replaces, name } = offer.value!
  const made = await api.post<MyPlugin>('/me/plugins', { token })
  ui.toast(t(replaces ? 'myPlugin.updated' : 'myPlugin.added', { name }))
  open.value = false
  emit('done', made)
})
watch(open, (o) => {
  if (!o) return
  offer.value = null
  q.value = problem.value = ''
  if (props.update) look(props.update)
  else load()
}, { immediate: true })
const found = computed(() => (q.value.trim() ? findIn((list.value ?? []).map(p => ({ ...p, more: `${p.description} ${p.author}` })), q.value, 100) : list.value ?? []))
const stale = (p: One) => !!p.installed && p.installed !== p.version
const facts = (p: One) => (p.categories?.length ? p.categories : p.provides ?? []).slice(0, 2).map(tagName).join(', ')
const title = computed(() => (offer.value ? t(offer.value.replaces ? 'plugin.updateQ' : 'plugin.installQ', { name: offer.value.name }) : t('myPlugin.catalog')))
</script>

<template>
  <Modal v-model:open="open" :title="title" :wide="!offer">
    <div v-if="offer" class="form">
      <div class="plugabout"><PluginIcon :icon="offer.icon" :ability="mainAbility(offer.provides)" :size="48" /><div class="grid min-w-0 gap-1"><p class="field__hint wrap-anywhere"><Dots :parts="[offer.author, offer.replaces && offer.replaces !== offer.version ? $t('plugin.fromTo', { a: offer.replaces, b: offer.version }) : $t('plugin.version', { v: offer.version })]" /></p><p class="state__text wrap-anywhere">{{ offer.description }}</p></div></div>
      <section><h3 class="plug__title">{{ $t('plg.rights') }}</h3><PluginRights :hosts="offer.hosts" :access="offer.access" :new-hosts="offer.replaces ? offer.newHosts : []" :new-access="offer.replaces ? offer.newAccess : []" /></section>
      <p v-if="problem" class="err" role="alert">{{ problem }}</p>
      <div class="form__actions"><button type="button" class="btn btn--play" :disabled="!!busy" @click="take"><Ic v-if="busy" n="ph:circle-notch" class="spin" /><span>{{ $t(offer.replaces ? 'plugin.update' : 'myPlugin.take') }}</span></button><button type="button" class="btn btn--text" @click="update ? open = false : offer = null">{{ $t(update ? 'act.cancel' : 'act.back') }}</button></div>
    </div>
    <template v-else>
      <p v-if="problem" class="err mb-4" role="alert">{{ problem }} <button type="button" class="link" @click="update ? look(update) : load()">{{ $t('act.retry') }}</button></p>
      <div v-if="!list && !problem" class="grid gap-3" role="status" :aria-label="$t('plugin.reading')"><span v-for="n in 3" :key="n" class="sk h-14" /></div>
      <template v-else-if="list">
        <input v-if="list.length > 6" v-model="q" class="input input--sm mb-3" type="search" :placeholder="$t('plugin.search')" :aria-label="$t('plugin.search')">
        <p v-if="!found.length" class="state__text" role="status">{{ $t(list.length ? 'plugin.nothing' : 'myPlugin.none') }}</p>
        <div v-else class="lines"><div v-for="p in found" :key="p.key" class="line"><PluginIcon :icon="p.icon" :ability="mainAbility(p.provides)" :size="32" /><span class="line__main"><span class="line__name">{{ p.name }}</span><span class="line__meta whitespace-normal!">{{ p.description }}</span><span class="line__meta">{{ facts(p) }}</span></span>
          <span v-if="p.installed && !stale(p)" class="line__meta flex-none">{{ $t('myPlugin.here') }}</span><span v-else-if="p.common && !p.installed" class="line__meta flex-none">{{ $t('myPlugin.common') }}</span><button v-else type="button" class="btn btn--ghost btn--sm flex-none" :disabled="!!busy" :aria-label="`${$t(p.installed ? 'plugin.update' : 'myPlugin.take')}: ${p.name}`" @click="look(p.key)"><Ic v-if="busy === p.key" n="ph:circle-notch" class="spin" /><span>{{ $t(p.installed ? 'plugin.update' : 'myPlugin.take') }}</span></button></div></div>
      </template>
    </template>
  </Modal>
</template>

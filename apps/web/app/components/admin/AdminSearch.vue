<script setup lang="ts">
import type { AdminHit } from '~/api/types'
import { DialogContent, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from 'reka-ui'
import { api } from '~/api/client'
// Поиск по управлению: страницы, настройки и дела знает сам сайт, людей и тайтлы ищет сервер
const { t, te } = useI18n()
const board = useAdmin()
const { act } = useAct()
const auth = useAuth()
const map = useAdminMap()
const q = ref('')
const at = ref(0)
interface Row { key: string, icon: string, /** значок самого плагина */ image?: string | null, name: string, note?: string | null, more?: string, go: () => unknown }

const pages = computed<Row[]>(() => map.groups.value.flatMap(g => g.pages.map(p => ({ key: p.id, icon: g.icon, name: t(`adm.page.${p.id}`), note: g.pages.length > 1 ? t(`adm.group.${g.id}`) : null, more: `${t(`adm.group.${g.id}`)} ${t(`adm.words.${p.id}`)}`, go: () => navigateTo(p.to) }))))
const settings = computed<Row[]>(() => map.settings.value.map((s) => {
  const id = settingId(s)
  const note = te(`cfg.f.${id}.note`) ? t(`cfg.f.${id}.note`) : ''
  return { key: `s-${id}`, icon: 'ph:sliders-horizontal', name: t(`cfg.f.${id}.name`), note: `${t('adm.group.settings')} · ${t(`adm.page.${s.topic}`)}`, more: `${note} ${t(`cfg.f.${id}.words`)} ${t(`cfg.block.${s.block}`)}`, go: () => navigateTo({ path: `/admin/settings/${s.topic}`, hash: `#${id}` }) }
}))
const run = (path: string) => act(() => api.post(path), t('adm.do.started'))
const deeds = computed<Row[]>(() => [
  { key: 'd-invite', icon: 'ph:user-plus', name: t('adm.do.invite'), go: () => navigateTo('/admin/people/invites?new=1') },
  { key: 'd-library', icon: 'ph:folder-plus', name: t('adm.do.library'), go: () => navigateTo('/admin/libraries/new') },
  ...(auth.downloadsOn ? [{ key: 'd-source', icon: 'ph:plus', name: t('adm.do.source'), go: () => navigateTo('/admin/sources/new') }, { key: 'd-sources', icon: 'ph:pulse', name: t('adm.do.sources'), go: () => run('/admin/indexers/test') }] : []),
  { key: 'd-train', icon: 'ph:thumbs-up', name: t('adm.do.train'), go: () => run('/admin/taste/train') },
  { key: 'd-backup', icon: 'ph:floppy-disk', name: t('adm.do.backup'), go: () => run('/admin/backup') },
])

const ICONS: Record<AdminHit['kind'], string> = { title: 'ph:film-strip', person: 'ph:user', source: 'ph:plugs-connected', plugin: 'ph:puzzle-piece', library: 'ph:folder' }
const asked = refDebounced(q, 200)
const { data: hits, pending } = useLoad(async (s) => {
  const text = asked.value.trim()
  if (text.length < 2 || !board.seeking) return []
  // Старый сервер искать не умеет: страниц и настроек это не касается
  try {
    const list = await api.get<AdminHit[]>('/admin/search', { q: text }, s)
    return list.length || findIn(pages.value, text, 1).length ? list : await api.get<AdminHit[]>('/admin/search', { q: swapLayout(text) }, s)
  }
  catch (e) { if ((e as Error).name === 'AbortError') throw e; return [] }
}, [asked])
const groups = computed(() => {
  const text = q.value.trim()
  if (!text) return [{ id: 'pages', rows: pages.value.filter(p => ['people', 'libraries', 'sources', 'plugins', 'general', 'logs'].includes(p.key)) }, { id: 'deeds', rows: deeds.value }]
  return [
    { id: 'pages', rows: findIn(pages.value, text, 5) },
    { id: 'settings', rows: findIn(settings.value, text, 6) },
    { id: 'deeds', rows: findIn(deeds.value, text, 3) },
    { id: 'found', rows: (hits.value ?? []).slice(0, 12).map((h): Row => ({ key: `h-${h.kind}${h.id}`, icon: ICONS[h.kind], image: h.icon, name: h.name, note: [t(`adm.hit.${h.kind}`), h.note].filter(Boolean).join(' · '), go: () => navigateTo(h.link) })) },
  ].filter(g => g.rows.length)
})
const flat = computed(() => groups.value.flatMap(g => g.rows))
watch(q, () => { at.value = 0 })
watch(() => board.seeking, (o) => { if (o) { q.value = ''; at.value = 0 } })
const box = useTemplateRef<HTMLElement>('box')
async function move(by: number) {
  if (!flat.value.length) return
  at.value = (at.value + by + flat.value.length) % flat.value.length
  await nextTick()
  box.value?.querySelector('[aria-selected=true]')?.scrollIntoView({ block: 'nearest' })
}
function pick(r?: Row) { if (!r) return; board.seeking = false; r.go() }
</script>

<template>
  <DialogRoot v-model:open="board.seeking">
    <DialogPortal>
      <DialogOverlay class="dlg-back" />
      <DialogContent class="dlg seek" :aria-describedby="undefined">
        <DialogTitle class="sr-only">{{ $t('adm.search') }}</DialogTitle>
        <div class="seek__field"><Ic n="ph:magnifying-glass" /><input v-model="q" type="text" role="combobox" aria-expanded="true" aria-controls="seek-list" :aria-activedescendant="flat[at] ? `seek-${flat[at]!.key}` : undefined" :aria-label="$t('adm.search')" :placeholder="$t('adm.searchHint')" autocomplete="off" spellcheck="false" enterkeyhint="go" @keydown.down.prevent="move(1)" @keydown.up.prevent="move(-1)" @keydown.enter.prevent="pick(flat[at])"><Ic v-if="pending && q.trim().length > 1" n="ph:circle-notch" class="spin" /><button type="button" class="btn btn--text only-phone" @click="board.seeking = false">{{ $t('act.cancel') }}</button></div>
        <div id="seek-list" ref="box" class="seek__list" role="listbox" :aria-label="$t('adm.search')">
          <p v-if="!flat.length" class="seek__none" role="status">{{ $t(pending ? 'admin.searching' : 'adm.nothing') }}</p>
          <div v-for="g in groups" :key="g.id" role="group" :aria-label="$t(`adm.found.${g.id}`)"><p class="seek__title" aria-hidden="true">{{ $t(`adm.found.${g.id}`) }}</p>
            <div v-for="r in g.rows" :id="`seek-${r.key}`" :key="r.key" class="seek__row" role="option" :aria-selected="flat[at] === r" @pointermove="at = flat.indexOf(r)" @click="pick(r)"><PluginIcon v-if="r.image" :icon="r.image" :size="20" /><Ic v-else :n="r.icon" /><span class="seek__name">{{ r.name }}</span><span v-if="r.note" class="seek__note">{{ r.note }}</span></div></div>
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

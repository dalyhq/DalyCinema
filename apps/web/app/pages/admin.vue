<script setup lang="ts">
const { t } = useI18n()
const route = useRoute()
const board = useAdmin()
const { cur } = useAdminMap()
useHead({ title: () => (cur.value ? t(`adm.page.${cur.value.page.id}`) : t('nav.admin')) })

board.refresh()
const visible = useDocumentVisibility()
// На обзоре видно, кто что смотрит: там свежее
let turn = 0
useIntervalFn(() => { if (visible.value === 'visible' && (route.path === '/admin' || ++turn % 6 === 0)) board.refresh() }, 10_000)
watch(() => route.path, (_, was) => { menu.value = false; if (was === '/admin' || route.path === '/admin') board.refresh() })

const mac = /Mac|iP(hone|ad)/.test(navigator.platform)
useEventListener(window, 'keydown', (e) => { if ((mac ? e.metaKey : e.ctrlKey) && e.code === 'KeyK') { e.preventDefault(); board.seeking = !board.seeking } })

const menu = ref(false)
const total = computed(() => Object.values(board.waiting).reduce((a, b) => a + b, 0))
const tabs = useTemplateRef<HTMLElement>('tabs')
const reveal = async () => { await nextTick(); const a = tabs.value?.querySelector<HTMLElement>('[aria-current]'); if (a) tabs.value!.scrollLeft = a.offsetLeft - (tabs.value!.clientWidth - a.offsetWidth) / 2 }
onMounted(reveal)
watch(() => route.path, reveal)
</script>

<template>
  <div class="page--plain"><div class="admin">
    <nav class="admin__side" :aria-label="$t('nav.admin')">
      <button type="button" class="admin__seek" @click="board.seeking = true"><Ic n="ph:magnifying-glass" /><span>{{ $t('adm.find') }}</span><kbd>{{ mac ? '⌘K' : 'Ctrl K' }}</kbd></button>
      <AdminMenu />
    </nav>
    <div class="admin__bar">
      <button type="button" class="admin__open" aria-haspopup="dialog" @click="menu = true"><span class="admin__burger"><Ic n="ph:list" /><b v-if="total" class="admin__dot" role="img" :aria-label="$t('adm.total', { n: total })" /></span><span>{{ $t(cur ? `adm.group.${cur.group.id}` : 'nav.admin') }}</span></button>
      <button type="button" class="icon-btn" :aria-label="$t('adm.search')" @click="board.seeking = true"><Ic n="ph:magnifying-glass" /></button>
      <div v-if="cur && cur.group.pages.length > 1" ref="tabs" class="admin__tabs"><NuxtLink v-for="p in cur.group.pages" :key="p.id" :to="p.to" :aria-current="p === cur.page ? 'page' : undefined">{{ $t(`adm.page.${p.id}`) }}<span v-if="board.waiting[p.id]" class="amenu__n">{{ board.waiting[p.id] }}</span></NuxtLink></div>
    </div>
    <div class="admin__page"><NuxtPage :page-key="r => r.path" /></div>
    <Modal v-model:open="menu" :title="$t('nav.admin')"><AdminMenu all /></Modal>
    <AdminSearch />
  </div></div>
</template>

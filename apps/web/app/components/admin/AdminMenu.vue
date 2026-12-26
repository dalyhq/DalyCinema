<script setup lang="ts">
// Меню управления: на компьютере — сбоку с раскрытым разделом, на телефоне — списком целиком
defineProps<{ /** показать страницы всех разделов */ all?: boolean }>()
const { t } = useI18n()
const board = useAdmin()
const { groups, cur } = useAdminMap()
const sum = (g: (typeof ADMIN_GROUPS)[number]) => g.pages.reduce((n, p) => n + (board.waiting[p.id] ?? 0), 0)
const spoken = (label: string, n: number) => (n ? t('adm.waits', { label, n }) : undefined)
</script>

<template>
  <ul class="amenu" :class="{ 'amenu--all': all }">
    <li v-for="g in groups" :key="g.id">
      <NuxtLink class="amenu__group" :to="g.pages[0]!.to" :class="{ 'is-active': g === cur?.group, 'is-here': g === cur?.group && g.pages.length === 1 }" :aria-current="g === cur?.group && g.pages.length === 1 ? 'page' : undefined" :aria-label="spoken($t(`adm.group.${g.id}`), g === cur?.group || all ? 0 : sum(g))"><Ic :n="g.icon" /><span>{{ $t(`adm.group.${g.id}`) }}</span><span v-if="sum(g) && !all && g !== cur?.group" class="amenu__n">{{ sum(g) }}</span></NuxtLink>
      <ul v-if="g.pages.length > 1 && (all || g === cur?.group)" class="amenu__sub"><li v-for="p in g.pages" :key="p.id"><NuxtLink :to="p.to" :aria-current="p === cur?.page ? 'page' : undefined" :aria-label="spoken($t(`adm.page.${p.id}`), board.waiting[p.id] ?? 0)"><span>{{ $t(`adm.page.${p.id}`) }}</span><span v-if="board.waiting[p.id]" class="amenu__n">{{ board.waiting[p.id] }}</span></NuxtLink></li></ul>
    </li>
  </ul>
</template>

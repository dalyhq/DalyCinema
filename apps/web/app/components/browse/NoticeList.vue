<script setup lang="ts">
import type { Notice, NoticeKind } from '~/api/types'
// Уведомления: одна строка — одна новость, нажатие ведёт к делу. Живёт и под колокольчиком, и отдельной страницей
const emit = defineEmits<{ go: [] }>()
const inbox = useInbox()
const fmt = useFmt()
const ICONS: Record<NoticeKind, string> = { episode: 'ph:play-circle', available: 'ph:check-circle', request: 'ph:hand-waving', approved: 'ph:thumbs-up', declined: 'ph:x-circle', problem: 'ph:warning-circle', friend: 'ph:user-plus', invite: 'ph:users-three', advice: 'ph:paper-plane-tilt', released: 'ph:film-slate', report: 'ph:flag' }
function go(n: Notice) {
  inbox.read([n.id])
  emit('go')
  // Адрес даёт сервер, но с сайта он не уводит
  if (/^\/(?!\/)/.test(n.href)) navigateTo(n.href)
}
</script>

<template>
  <ErrorBlock v-if="inbox.error && !inbox.items" :error="inbox.error" @retry="inbox.notices()" />
  <div v-else-if="!inbox.items" class="grid gap-3 py-3"><div v-for="n in 4" :key="n" class="sk h-14" /></div>
  <p v-else-if="!inbox.items.length" class="notices__none">{{ $t('notice.none') }}</p>
  <ul v-else class="notices">
    <li v-for="x in inbox.items" :key="x.id"><button type="button" class="notice" :class="{ 'is-new': !x.read }" @click="go(x)">
      <span class="notice__img"><Art v-if="x.image" :src="x.image" :w="80" title="" /><Ic v-else :n="ICONS[x.kind]" /></span>
      <span class="notice__main"><span class="notice__title">{{ x.title }}<span v-if="!x.read" class="sr-only"> · {{ $t('notice.new') }}</span></span><span class="notice__text">{{ x.text }}</span><span class="notice__ago">{{ fmt.ago(x.at) }}</span></span>
    </button></li>
  </ul>
</template>

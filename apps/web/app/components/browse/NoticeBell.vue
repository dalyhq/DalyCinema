<script setup lang="ts">
import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from 'reka-ui'
const inbox = useInbox()
const route = useRoute()
const open = ref(false)
watch(open, (o) => { if (o) inbox.notices() })
watch(() => route.fullPath, () => { open.value = false })
</script>

<template>
  <PopoverRoot v-model:open="open">
    <PopoverTrigger class="icon-btn" :class="{ 'has-dot': inbox.unread }" :aria-label="inbox.unread ? $t('notice.unread', { n: inbox.unread }) : $t('notice.title')"><Ic n="ph:bell" /></PopoverTrigger>
    <PopoverPortal>
      <PopoverContent class="pop pop--notices" align="end" :side-offset="6" :collision-padding="12" :aria-label="$t('notice.title')">
        <div class="pop__head"><h2>{{ $t('notice.title') }}</h2><button v-if="inbox.unread" type="button" class="btn btn--text btn--sm" @click="inbox.read()">{{ $t('notice.readAll') }}</button></div>
        <NoticeList @go="open = false" />
      </PopoverContent>
    </PopoverPortal>
  </PopoverRoot>
</template>

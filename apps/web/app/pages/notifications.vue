<script setup lang="ts">
const inbox = useInbox()
useHead({ title: useI18n().t('notice.title') })
onMounted(() => inbox.notices())
</script>

<template>
  <div class="page--plain page--narrow">
    <div class="page__head"><h1 class="page__title">{{ $t('notice.title') }}</h1><div v-if="inbox.unread" class="page__end"><button type="button" class="btn btn--text" @click="inbox.read()">{{ $t('notice.readAll') }}</button></div></div>
    <NoticeList />
  </div>
</template>

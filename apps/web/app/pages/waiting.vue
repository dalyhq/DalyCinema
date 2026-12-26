<script setup lang="ts">
definePageMeta({ layout: 'bare' })
const auth = useAuth()
useHead({ title: useI18n().t('waiting.title') })
// Роль выдали — человек попадает внутрь сам, без перезагрузки
useIntervalFn(async () => { await auth.load(); if (auth.me?.roles.length) await navigateTo('/') }, 10_000)
</script>

<template>
  <div class="gate"><div class="gate__in">
    <Glyph class="gate__glyph" />
    <h1 class="gate__title">{{ $t(auth.barred ? auth.barred.code === 'blocked' ? 'barred.blocked' : 'barred.expired' : 'waiting.title') }}</h1>
    <p class="gate__text">{{ auth.barred ? sentence(auth.barred.message) || $t('barred.text') : $t('waiting.text', { name: auth.me?.name }) }}</p>
    <button class="btn btn--ghost" type="button" @click="auth.logout()">{{ $t('nav.logout') }}</button>
  </div></div>
</template>

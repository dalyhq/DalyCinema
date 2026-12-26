<script setup lang="ts">
const auth = useAuth()
const { profileMenu } = useNav()
</script>

<template>
  <header class="phone-head"><Logo /><span class="phone-head__end"><button class="avatar" type="button" :aria-label="$t('nav.profile', { name: auth.me?.name })" @click="profileMenu($event.currentTarget as Element)"><Face :name="auth.me?.name ?? ''" :src="auth.me?.avatarUrl" /></button></span></header>
</template>

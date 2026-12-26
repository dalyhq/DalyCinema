<script setup lang="ts">
// Без ключа TMDB витрина неполная: сказать об этом есть смысл только тому, кто может его добавить
defineProps<{ off?: boolean }>()
const auth = useAuth()
</script>

<template>
  <p v-if="off && auth.isAdmin" class="field__hint mb-4">{{ $t('explore.off') }} <NuxtLink class="text-fg-2 underline decoration-fg-4 underline-offset-4 hover:text-fg" to="/admin/system">{{ $t('explore.offAct') }}</NuxtLink></p>
</template>

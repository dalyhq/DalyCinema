<script setup lang="ts">
import type { NuxtError } from '#app'
defineProps<{ error: NuxtError }>()
</script>

<template>
  <div class="gate">
    <StateBlock :title="$t(error.statusCode === 404 ? 'err.missing' : 'err.title')" :text="$t(error.statusCode === 404 ? 'err.missingText' : 'err.common')">
      <button class="btn btn--ghost" type="button" @click="clearError({ redirect: '/' })">{{ $t('nav.home') }}</button>
    </StateBlock>
  </div>
</template>

<script setup lang="ts">
import type { MarkerType } from '~/api/types'
defineProps<{ type: MarkerType }>()
</script>

<template>
  <button class="skip" type="button" aria-keyshortcuts="S">{{ $t(`player.skip.${type}`) }}</button>
</template>

<script setup lang="ts">
import { ApiFailure } from '~/api/client'
const props = defineProps<{ error: unknown }>()
defineEmits<{ retry: [] }>()
const fmt = useFmt()
const missing = computed(() => props.error instanceof ApiFailure && props.error.status === 404)
</script>

<template>
  <StateBlock :title="missing ? $t('err.missing') : $t('err.title')" :text="missing ? $t('err.missingText') : fmt.error(error)">
    <NuxtLink v-if="missing" class="btn btn--ghost" to="/">{{ $t('nav.home') }}</NuxtLink>
    <button v-else class="btn btn--ghost" type="button" @click="$emit('retry')"><Ic n="ph:arrow-clockwise" /><span>{{ $t('act.retry') }}</span></button>
  </StateBlock>
</template>

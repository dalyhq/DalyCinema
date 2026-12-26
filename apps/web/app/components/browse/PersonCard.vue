<script setup lang="ts">
import type { Person } from '~/api/types'
defineProps<{ p: Person }>()
</script>

<template><NuxtLink class="person" :to="`/person/${p.id}`"><img v-if="p.photo" :src="imgUrl(p.photo, 200)" :srcset="imgSet(p.photo, 160)" alt="" loading="lazy" decoding="async"><span v-else class="person__mono" aria-hidden="true">{{ initials(p.name) }}</span><span class="person__name">{{ p.name }}</span><span class="person__role">{{ p.role || p.job }}</span></NuxtLink></template>

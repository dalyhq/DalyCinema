<script setup lang="ts">
import type { Blocked } from '~/api/types'
import { api } from '~/api/client'
// Кого человек заблокировал. Никого — раздела нет
const safety = useSafety()
const auth = useAuth()
const { data } = useLoad(async s => (auth.me?.safety ? await api.get<Blocked[]>('/blocks', undefined, s) : []), [() => safety.turn])
</script>

<template>
  <section v-if="data?.length" id="set-blocked" class="sect"><h2 class="sect__title mb-3">{{ $t('safe.list') }}</h2><ul class="lines"><li v-for="p in data" :key="p.id" class="line"><FriendFace :name="p.name" :src="p.avatarUrl" /><span class="line__main"><span class="line__name">{{ p.name }}</span></span><button type="button" class="btn btn--text" :disabled="safety.busy" :aria-label="$t('safe.unblockName', { name: p.name })" @click="safety.unblock(p)">{{ $t('safe.unblock') }}</button></li></ul></section>
</template>

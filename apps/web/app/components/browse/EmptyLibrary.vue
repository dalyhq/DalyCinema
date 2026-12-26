<script setup lang="ts">
import type { Library } from '~/api/types'
import { api } from '~/api/client'
// Пусто бывает по разным причинам: нет папок, папки ещё читаются, в них ничего не нашлось
const auth = useAuth()
const { data } = useLoad(async () => (auth.isAdmin ? await api.get<Library[]>('/admin/libraries') : null))
const scanning = computed(() => data.value?.some(l => l.scanning))
</script>

<template>
  <StateBlock v-if="!auth.isAdmin" :title="$t('empty.user')" :text="$t('empty.userText')" />
  <StateBlock v-else-if="data && !data.length" :title="$t('empty.first')" :text="$t('empty.firstText')">
    <NuxtLink class="btn btn--play" to="/admin/libraries/new"><Ic n="ph:folder-plus" /><span>{{ $t('empty.add') }}</span></NuxtLink>
  </StateBlock>
  <StateBlock v-else-if="data" :title="$t(scanning ? 'empty.scanning' : 'empty.none')" :text="$t(scanning ? 'empty.scanningText' : 'empty.noneText')">
    <NuxtLink class="btn btn--ghost" to="/admin/libraries">{{ $t('admin.libraries') }}</NuxtLink>
    <NuxtLink v-if="!scanning" class="btn btn--ghost" to="/admin/files">{{ $t('admin.files') }}</NuxtLink>
  </StateBlock>
</template>

<script setup lang="ts">
import type { QualityProfile } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const { data, error, reload } = useLoad(() => api.get<QualityProfile[]>('/admin/profiles'))
/** Профиль одной фразой: что берём, откуда, с какой озвучкой */
const sum = (p: QualityProfile) => [
  p.heights.map(heightName).join(', ') || t('profile.anyHeight'),
  p.sources.map(s => t(`profile.source.${s}`)).join(', '),
  p.langs.length > 0 && (p.requireLang ? t('profile.onlyLangs', { list: fmt.langList(p.langs) }) : fmt.langList(p.langs)),
  p.upgradeTo && t('profile.until', { q: heightName(p.upgradeTo) }),
]
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('admin.profiles') }}</h1><div v-if="data?.length" class="page__end"><NuxtLink class="btn btn--ghost btn--sm" to="/admin/profiles/new"><Ic n="ph:plus" /><span>{{ $t('profile.new') }}</span></NuxtLink></div></div>
    <p class="sect__lead">{{ $t('profile.note') }}</p>
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <div v-else class="lines"><NuxtLink v-for="p in data ?? []" :key="p.id" class="line line--btn" :to="`/admin/profiles/${p.id}`"><span class="line__main"><span class="line__name">{{ p.name }}</span><span class="line__meta"><Dots :parts="sum(p)" /></span></span><span v-if="p.isDefault" class="line__meta">{{ $t('profile.default') }}</span><Ic n="ph:caret-right" class="text-fg-4" /></NuxtLink></div>
  </div>
</template>

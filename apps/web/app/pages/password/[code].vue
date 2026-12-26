<script setup lang="ts">
import type { PasswordLink } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// Новый пароль по одноразовой ссылке от администратора
definePageMeta({ layout: 'bare' })
const { t } = useI18n()
const auth = useAuth()
const route = useRoute()
const url = `/auth/link/${encodeURIComponent(String((route.params as { code: string }).code))}`
const { data, error, pending, reload } = useLoad(() => api.get<PasswordLink>(url))
const gone = computed(() => error.value instanceof ApiFailure && error.value.status === 404)
useHead({ title: () => t('signin.newTitle') })
async function done() { await auth.load(); await navigateTo('/', { replace: true }) }
</script>

<template>
  <div class="gate"><div class="gate__in">
    <Glyph class="gate__glyph" />
    <template v-if="data"><h1 class="gate__title">{{ data.name }}</h1><p class="gate__text">{{ $t(data.login ? 'signin.newText' : 'signin.firstText') }}</p><AccountForm :url="url" :login="data.login" :action="$t('login.enter')" @done="done" @failed="reload" /></template>
    <template v-else-if="gone"><h1 class="gate__title">{{ $t('signin.gone') }}</h1><p class="gate__text">{{ $t('signin.goneText') }}</p><NuxtLink class="btn btn--ghost" to="/">{{ $t(auth.me ? 'nav.home' : 'login.enter') }}</NuxtLink></template>
    <ErrorBlock v-else-if="error && !pending" :error="error" @retry="reload" />
  </div></div>
</template>

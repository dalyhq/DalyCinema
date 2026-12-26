<script setup lang="ts">
import type { InviteView } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// Приглашение: доступ получает тот аккаунт, которым войдут
definePageMeta({ layout: 'bare' })
const { t } = useI18n()
const fmt = useFmt()
const auth = useAuth()
const route = useRoute()
const code = String((route.params as { code: string }).code)
const { data, error, pending, reload } = useLoad(() => api.get<InviteView>(`/invites/${encodeURIComponent(code)}`))
const gone = computed(() => error.value instanceof ApiFailure && error.value.status === 404)
useHead({ title: () => t('inv.joinPage') })
async function done() { await auth.load(); await navigateTo('/', { replace: true }) }
</script>

<template>
  <div class="gate"><div class="gate__in">
    <Glyph class="gate__glyph" />
    <template v-if="data">
      <h1 class="gate__title">{{ data.serverName }}</h1>
      <p class="gate__text">{{ data.invitedBy ? $t('inv.joinBy', { name: data.invitedBy }) : $t('inv.joinText') }}<template v-if="data.expiresAt">{{ ' ' }}{{ $t('inv.joinUntil', { date: fmt.date(data.expiresAt) }) }}</template></p>
      <a v-if="auth.methods?.oidc" class="btn btn--play" :href="`/api/auth/oidc/login?invite=${encodeURIComponent(code)}&next=/`">{{ $t(auth.me ? 'inv.joinAs' : 'login.oidc', { name: auth.me ? auth.me.name : auth.methods.oidc.name }) }}</a>
      <template v-if="auth.methods?.accounts && !auth.me"><p v-if="auth.methods.oidc" class="gate__text mb-0! mt-3">{{ $t('signin.orOwn') }}</p><AccountForm :url="`/invites/${encodeURIComponent(code)}/account`" :action="$t('signin.create')" @done="done" /><NuxtLink class="btn btn--text justify-center" to="/login">{{ $t('signin.have') }}</NuxtLink></template>
      <template v-else-if="!auth.methods?.oidc"><p class="gate__text">{{ $t(auth.me ? 'signin.inAlready' : 'login.none', { name: auth.me?.name }) }}</p><NuxtLink v-if="auth.me" class="btn btn--ghost" to="/">{{ $t('nav.home') }}</NuxtLink></template>
    </template>
    <template v-else-if="gone"><h1 class="gate__title">{{ $t('inv.gone') }}</h1><p class="gate__text">{{ sentence((error as ApiFailure).message) || $t('inv.goneText') }}</p><NuxtLink class="btn btn--ghost" to="/">{{ $t(auth.me ? 'nav.home' : 'login.enter') }}</NuxtLink></template>
    <ErrorBlock v-else-if="error && !pending" :error="error" @retry="reload" />
  </div></div>
</template>

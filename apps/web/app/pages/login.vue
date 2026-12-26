<script setup lang="ts">
import { ApiFailure, api } from '~/api/client'
definePageMeta({ layout: 'bare' })
const { t } = useI18n()
useHead({ title: t('login.title') })
const auth = useAuth()
const apps = useApps()
const route = useRoute()
// Только свой путь: чужой адрес в next не принимаем
const next = computed(() => { const n = String(route.query.next ?? '/'); return /^\/(?![/\\])/.test(n) ? n : '/' })
const password = ref('')
const wrong = ref('')
const busy = ref(false)
/** Главная кнопка одна: провайдер, своё имя, гость — что из этого есть */
const m = computed(() => auth.methods)
const emergency = ref(!m.value?.oidc && !m.value?.local && !m.value?.demo)
const named = ref(!m.value?.oidc)
const who = reactive({ login: '', password: '' })
const fmt = useFmt()
async function enter(how: 'password' | 'local' | 'demo', body: object) {
  busy.value = true
  wrong.value = ''
  try {
    await api.post(`/auth/${how}`, body)
    await auth.load()
    await navigateTo(next.value, { replace: true })
  }
  catch (e) { wrong.value = e instanceof ApiFailure && e.code === 'wrong_password' ? t('login.wrong') : fmt.error(e) }
  busy.value = false
}
</script>

<template>
  <div class="gate"><div class="gate__in">
    <Glyph class="gate__glyph" />
    <h1 class="gate__title">{{ auth.methods?.serverName || 'DalyCinema' }}</h1>
    <p class="gate__text">{{ auth.methods?.branding?.loginText || $t('login.text') }}</p>
    <p v-if="route.query.error" class="err" role="alert">{{ $te(`login.err.${route.query.error}`) ? $t(`login.err.${route.query.error}`) : $t('login.err.common') }}</p>
    <a v-if="auth.methods?.oidc" class="btn btn--play" :href="`/api/auth/oidc/login?next=${encodeURIComponent(next)}`">{{ $t('login.oidc', { name: auth.methods.oidc.name }) }}</a>
    <template v-if="m?.local">
      <button v-if="!named" type="button" class="btn btn--ghost justify-center" @click="named = true; emergency = false">{{ $t('entry.named') }}</button>
      <form v-else class="grid gap-3" @submit.prevent="enter('local', who)">
        <label class="field"><span class="field__label">{{ $t('entry.login') }}</span><input v-model.trim="who.login" class="input" autocomplete="username" autocapitalize="none" spellcheck="false" required></label>
        <label class="field"><span class="field__label">{{ $t('entry.password') }}</span><input v-model="who.password" class="input" type="password" autocomplete="current-password" required></label>
        <button class="btn justify-center" :class="m.oidc ? 'btn--ghost' : 'btn--play'" :disabled="busy || !who.login || !who.password">{{ $t('login.enter') }}</button>
      </form>
    </template>
    <button v-if="m?.demo" type="button" class="btn justify-center" :class="m.oidc || m.local ? 'btn--ghost' : 'btn--play'" :disabled="busy" @click="enter('demo', {})">{{ $t('entry.demo') }}</button>
    <p v-if="wrong && !emergency" class="err" role="alert">{{ wrong }}</p>
    <template v-if="auth.methods?.password">
      <button v-if="!emergency" type="button" class="btn btn--text" @click="emergency = true; named = false; wrong = ''">{{ $t('login.emergency') }}</button>
      <form v-else class="grid gap-3" @submit.prevent="enter('password', { password })">
        <label class="field"><span class="field__label">{{ $t('login.password') }}</span><input v-model="password" class="input" type="password" autocomplete="current-password" :aria-invalid="!!wrong" required></label>
        <p v-if="wrong" class="err" role="alert">{{ wrong }}</p>
        <button class="btn" :class="m?.oidc || m?.local || m?.demo ? 'btn--ghost' : 'btn--play justify-center'" :disabled="busy || !password">{{ $t('login.enter') }}</button>
      </form>
    </template>
    <p v-if="auth.methods && !auth.methods.oidc && !auth.methods.password && !auth.methods.local && !auth.methods.demo" class="gate__text">{{ $t('login.none') }}</p>
    <LegalLinks><NuxtLink v-if="apps.any" to="/apps">{{ $t('apps.title') }}</NuxtLink></LegalLinks>
  </div></div>
</template>

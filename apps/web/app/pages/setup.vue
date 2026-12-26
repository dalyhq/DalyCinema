<script setup lang="ts">
import { api } from '~/api/client'
// Первый запуск: администратор, папки с кино, описания — и можно смотреть
definePageMeta({ layout: 'bare' })
const { t, locale } = useI18n()
const fmt = useFmt()
const auth = useAuth()
useHead({ title: () => t('first.title') })
const STEPS = ['account', 'folders', 'info', 'ready'] as const
const step = ref<typeof STEPS[number]>(auth.me ? 'folders' : 'account')
const at = computed(() => STEPS.indexOf(step.value))
const added = ref(0)
const key = ref('')
const busy = ref(false)
const problem = ref('')
async function created() { await auth.load(); if (auth.me) step.value = 'folders' }
// Администратор появился, пока страница была открыта: здесь делать уже нечего
async function refused(e: unknown) { if ((e as { code?: string }).code === 'already_set_up') { await auth.load(); await navigateTo('/login') } }
async function saveKey() {
  busy.value = true
  problem.value = ''
  try { if (key.value.trim()) await api.patch('/admin/settings', { tmdbKey: key.value.trim() }); step.value = 'ready' }
  catch (e) { problem.value = fmt.error(e) }
  busy.value = false
}
</script>

<template>
  <div class="gate"><div class="gate__in gate__in--wide">
    <Glyph class="gate__glyph" />
    <p class="line__meta">{{ $t('first.step', { n: at + 1, of: STEPS.length }) }}</p>
    <h1 class="gate__title">{{ $t(`first.${step}.title`) }}</h1>
    <p class="gate__text">{{ $t(step === 'ready' && !added ? 'first.ready.empty' : `first.${step}.text`) }}</p>
    <AccountForm v-if="step === 'account'" url="/auth/setup" :action="$t('first.account.do')" :extra="{ language: locale }" @done="created" @failed="refused" />
    <FirstFolders v-else-if="step === 'folders'" @done="added = $event; step = 'info'" />
    <form v-else-if="step === 'info'" class="grid gap-3" @submit.prevent="saveKey">
      <label class="field"><span class="field__label">{{ $t('first.info.key') }}</span><input v-model.trim="key" class="input" autocomplete="off" spellcheck="false" :aria-invalid="!!problem"><span class="field__hint">{{ $t('first.info.where') }} <a class="link" href="https://www.themoviedb.org/settings/api" target="_blank" rel="noopener">themoviedb.org</a></span></label>
      <p v-if="problem" class="err" role="alert">{{ problem }}</p>
      <button class="btn justify-center mt-2" :class="key ? 'btn--play' : 'btn--ghost'" :disabled="busy">{{ $t(key ? 'first.next' : 'first.later') }}</button>
    </form>
    <template v-else>
      <NuxtLink class="btn btn--play justify-center" to="/">{{ $t('first.ready.do') }}</NuxtLink>
      <NuxtLink class="btn btn--ghost justify-center" to="/admin/people/invites?new=1">{{ $t('first.ready.invite') }}</NuxtLink>
      <NuxtLink class="btn btn--text justify-center" to="/admin">{{ $t('first.ready.admin') }}</NuxtLink>
    </template>
  </div></div>
</template>

<script setup lang="ts">
import { ApiFailure, api } from '~/api/client'
// Смена своего пароля. Есть только у тех, кто входит по имени на этом сервере
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const auth = useAuth()
const open = ref(false)
const form = reactive({ current: '', password: '' })
const busy = ref(false)
const problem = ref<{ field?: string | null, text: string } | null>(null)
watch(open, () => { form.current = form.password = ''; problem.value = null })
async function save() {
  busy.value = true
  problem.value = null
  try { await api.put('/me/password', form); open.value = false; ui.toast(t('signin.changed')) }
  catch (e) { problem.value = { field: e instanceof ApiFailure ? e.field : null, text: fmt.error(e) } }
  busy.value = false
}
</script>

<template>
  <section v-if="auth.me?.login" class="sect">
    <SetRow id="password" :name="$t('entry.password')" :note="$t('signin.loginIs', { login: auth.me.login })"><button type="button" class="btn btn--text" @click="open = !open">{{ $t(open ? 'act.cancel' : 'signin.change') }}</button></SetRow>
    <form v-if="open" class="grid gap-3 mt-3 max-w-[360px]" @submit.prevent="save">
      <input class="sr-only" autocomplete="username" :value="auth.me.login" tabindex="-1" aria-hidden="true" readonly>
      <label class="field"><span class="field__label">{{ $t('signin.current') }}</span><input v-model="form.current" class="input" type="password" autocomplete="current-password" required :aria-invalid="problem?.field === 'current'"></label>
      <label class="field"><span class="field__label">{{ $t('signin.next') }}</span><input v-model="form.password" class="input" type="password" autocomplete="new-password" minlength="8" maxlength="200" required :aria-invalid="problem?.field === 'password'"><span class="field__hint">{{ $t('signin.othersOut') }}</span></label>
      <p v-if="problem" class="err" role="alert">{{ problem.text }}</p>
      <div><button class="btn btn--ghost" :disabled="busy || !form.current || form.password.length < 8">{{ $t('signin.change') }}</button></div>
    </form>
  </section>
</template>

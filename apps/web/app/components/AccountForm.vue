<script setup lang="ts">
import { ApiFailure, api } from '~/api/client'
// Своё имя и пароль: первый запуск, приглашение и новый пароль по ссылке
const props = defineProps<{ url: string, action: string, /** Имя уже есть, меняется только пароль */ login?: string | null, extra?: object }>()
const emit = defineEmits<{ done: [], failed: [e: unknown] }>()
const fmt = useFmt()
const form = reactive({ name: '', login: props.login ?? '', password: '' })
const shown = ref(false)
const busy = ref(false)
const problem = ref<{ field?: string | null, text: string } | null>(null)
const bad = (f: string) => problem.value?.field === f
async function save() {
  busy.value = true
  problem.value = null
  try {
    await api.post(props.url, { ...props.extra, ...form })
    emit('done')
  }
  catch (e) {
    problem.value = { field: e instanceof ApiFailure ? e.field : null, text: fmt.error(e) }
    emit('failed', e)
  }
  busy.value = false
}
</script>

<template>
  <form class="grid gap-3" @submit.prevent="save">
    <label v-if="login === undefined" class="field"><span class="field__label">{{ $t('signin.name') }}</span><input v-model="form.name" class="input" autocomplete="name" maxlength="60" :placeholder="form.login"></label>
    <label class="field"><span class="field__label">{{ $t('signin.login') }}</span><input v-model.trim="form.login" class="input" autocomplete="username" autocapitalize="none" spellcheck="false" maxlength="40" required :readonly="!!login" :aria-invalid="bad('login')"><span v-if="bad('login')" class="err" role="alert">{{ problem!.text }}</span></label>
    <label class="field"><span class="field__label">{{ $t('entry.password') }}</span><span class="peek"><input v-model="form.password" class="input" :type="shown ? 'text' : 'password'" autocomplete="new-password" minlength="8" maxlength="200" required :aria-invalid="bad('password')"><button type="button" class="icon-btn" :aria-label="$t(shown ? 'signin.hide' : 'signin.show')" @click="shown = !shown"><Ic :n="shown ? 'ph:eye-slash' : 'ph:eye'" /></button></span><span v-if="bad('password')" class="err" role="alert">{{ problem!.text }}</span><span v-else class="field__hint">{{ $t('signin.rule') }}</span></label>
    <p v-if="problem && !bad('login') && !bad('password')" class="err" role="alert">{{ problem.text }}</p>
    <button class="btn btn--play justify-center mt-2" :disabled="busy || !form.login || form.password.length < 8">{{ action }}</button>
  </form>
</template>

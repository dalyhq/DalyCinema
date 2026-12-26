<script setup lang="ts">
import type { Device } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
definePageMeta({ layout: 'bare' })
const { t } = useI18n()
useHead({ title: t('link.title') })
const route = useRoute()
const fmt = useFmt()
const code = ref(String(route.query.code ?? '').toUpperCase())
const device = shallowRef<{ id?: string, name: string, platform: string } | null>(null)
/** headset — показываем код шлему; foreign — такой код открыли обычной камерой, а он для приложения */
const state = ref<'enter' | 'confirm' | 'done' | 'headset' | 'foreign'>(route.hash.length > 1 ? 'foreign' : 'headset' in route.query ? 'headset' : 'enter')
// Ключ в адресе — одноразовый вход: в истории браузера ему не место
if (route.hash) history.replaceState(history.state, '', '/link')
const error = ref('')
const busy = ref(false)
const clean = computed(() => code.value.replace(/[^A-Z0-9]/gi, '').toUpperCase())
async function step(run: () => Promise<void>) {
  busy.value = true
  error.value = ''
  try { await run() }
  catch (e) { error.value = e instanceof ApiFailure && e.status === 404 ? t('link.wrong') : fmt.error(e) }
  busy.value = false
}
const find = () => step(async () => { device.value = await api.get(`/auth/device/${clean.value}`); state.value = 'confirm' })
const approve = () => step(async () => { await api.post(`/auth/device/${clean.value}/approve`); state.value = 'done' })
const entered = (d: Pick<Device, 'id' | 'name' | 'platform'>) => { device.value = d; state.value = 'done' }
const refuse = () => step(async () => { await api.del(`/me/devices/${device.value!.id}`); await navigateTo('/settings') })
if (clean.value && state.value === 'enter') find()
</script>

<template>
  <div class="gate"><div class="gate__in">
    <Glyph class="gate__glyph" />
    <template v-if="state === 'enter'">
      <h1 class="gate__title">{{ $t('link.title') }}</h1><p class="gate__text">{{ $t('link.text') }}</p>
      <form class="grid gap-3" @submit.prevent="find">
        <input v-model="code" class="input h-[60px]! text-center text-2xl! font-semibold tracking-[.2em] uppercase" :aria-label="$t('link.code')" autocomplete="one-time-code" autocapitalize="characters" maxlength="9" autofocus>
        <p v-if="error" class="err" role="alert">{{ error }}</p>
        <button class="btn btn--play" :disabled="busy || clean.length < 4">{{ $t('link.next') }}</button>
      </form>
      <button type="button" class="btn btn--text" @click="state = 'headset'"><Ic n="ph:virtual-reality" />{{ $t('link.headset') }}</button>
    </template>
    <template v-else-if="state === 'headset'">
      <h1 class="gate__title">{{ $t('link.headset') }}</h1><p class="gate__text">{{ $t('link.headsetText') }}</p>
      <HeadsetCode @taken="entered" />
      <p class="field__hint mt-2">{{ $t('link.headsetNote') }}</p>
      <NuxtLink class="btn btn--text" to="/">{{ $t('act.cancel') }}</NuxtLink>
    </template>
    <template v-else-if="state === 'foreign'">
      <h1 class="gate__title">{{ $t('link.foreign') }}</h1><p class="gate__text">{{ $t('link.foreignText') }}</p>
      <NuxtLink class="btn btn--ghost" to="/">{{ $t('nav.home') }}</NuxtLink>
    </template>
    <template v-else-if="state === 'confirm'">
      <h1 class="gate__title">{{ $t('link.confirm', { name: device?.name }) }}</h1><p class="gate__text">{{ $t('link.confirmText', { code: clean }) }}</p>
      <p v-if="error" class="err" role="alert">{{ error }}</p>
      <button class="btn btn--play" type="button" :disabled="busy" @click="approve">{{ $t('link.approve') }}</button>
      <NuxtLink class="btn btn--text" to="/">{{ $t('act.cancel') }}</NuxtLink>
    </template>
    <template v-else><h1 class="gate__title">{{ $t('link.done') }}</h1><p class="gate__text">{{ $t(device?.id ? 'link.entered' : 'link.doneText', { name: device?.name }) }}</p><p v-if="error" class="err" role="alert">{{ error }}</p><NuxtLink class="btn btn--ghost" to="/">{{ $t('nav.home') }}</NuxtLink><button v-if="device?.id" type="button" class="btn btn--text" :disabled="busy" @click="refuse">{{ $t('link.notMe') }}</button></template>
  </div></div>
</template>

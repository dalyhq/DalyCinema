<script setup lang="ts">
import type { DeviceOffer, DeviceOffered } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// QR-код, по которому шлем входит сам: в нём адрес сервера и одноразовый ключ. Пока окно открыто, код меняется
const emit = defineEmits<{ taken: [device: NonNullable<DeviceOffered['device']>] }>()
const offer = shallowRef<DeviceOffer | null>(null)
const error = shallowRef<unknown>(null)
let gone = false
let until = 0
const drop = (o: DeviceOffer | null) => { if (o) api.del(`/auth/device/offer/${o.id}`).catch(() => {}) }
async function renew() {
  const old = offer.value
  const next = await api.post<DeviceOffer>('/auth/device/offer')
  if (gone) return drop(next)
  offer.value = next
  // Меняем заранее: шлем мог уже считать код и ещё не успеть войти
  until = Date.now() + next.expiresInMs - 40_000
  if (old) setTimeout(() => drop(old), 15_000)
}
async function watchOver() {
  error.value = null
  try {
    while (!gone) {
      // Страница в фоне: код никто не видит
      if (document.hidden) { await new Promise(ok => setTimeout(ok, 1000)); continue }
      if (Date.now() >= until) await renew()
      await new Promise(ok => setTimeout(ok, 1500))
      if (gone || !offer.value) return
      const { device } = await api.get<DeviceOffered>(`/auth/device/offer/${offer.value.id}`).catch((e) => {
        if (e instanceof ApiFailure && e.status === 404) { until = 0; return { device: null } }
        throw e
      })
      if (device) { offer.value = null; return emit('taken', device) }
    }
  }
  catch (e) { if (!gone) { offer.value = null; error.value = e } }
}
onMounted(watchOver)
onBeforeUnmount(() => { gone = true; drop(offer.value) })
</script>

<template>
  <ErrorBlock v-if="error" class="py-6!" :error="error" @retry="() => { until = 0; watchOver() }" />
  <QrCode v-else-if="offer" :text="offer.url" :label="$t('link.headsetQr')" />
  <span v-else class="sk block w-full aspect-square rounded-lg!" aria-busy="true" />
</template>

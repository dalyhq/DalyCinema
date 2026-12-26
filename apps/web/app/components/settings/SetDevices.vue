<script setup lang="ts">
import type { Device } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const auth = useAuth()
const apps = useApps()
const fmt = useFmt()
const { act } = useAct()
const { data, error, reload } = useLoad(() => api.get<Device[]>('/me/devices'))
const drop = (d: Device) => act(async () => { await api.del(`/me/devices/${d.id}`); await reload() }, t('settings.deviceGone', { name: d.name }))
</script>

<template>
  <section id="set-devices" class="sect"><h2 class="sect__title mb-3!">{{ $t('settings.devicesIn') }}</h2>
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <div class="lines"><div v-for="d in data ?? []" :key="d.id" class="line"><Ic class="line__ic" :n="deviceIcon(d.platform)" /><span class="line__main"><span class="line__name">{{ d.name }}</span><span class="line__meta">{{ d.current ? $t('settings.thisDevice') : fmt.ago(d.lastSeenAt) }}</span></span><button v-if="!d.current" type="button" class="btn btn--text" @click="drop(d)">{{ $t('settings.signOut') }}</button></div></div>
    <div class="flex flex-wrap gap-3 mt-4"><NuxtLink class="btn btn--ghost" to="/link"><Ic n="ph:television-simple" /><span>{{ $t('link.title') }}</span></NuxtLink><NuxtLink class="btn btn--ghost" to="/link?headset"><Ic n="ph:virtual-reality" /><span>{{ $t('link.headset') }}</span></NuxtLink></div></section>
  <section id="set-remote" class="sect"><h2 class="sect__title mb-3!">{{ $t('remote.devices') }}</h2><RemotePanel /></section>
  <section v-if="apps.any" id="set-apps" class="sect"><div class="lines"><NuxtLink class="line line--btn" to="/apps"><Ic class="line__ic" n="ph:download-simple" /><span class="line__main"><span class="line__name">{{ $t('apps.title') }}</span></span><Ic n="ph:caret-right" class="line__ic text-base!" /></NuxtLink></div></section>
  <SetComputers v-if="auth.downloadsOn" />
</template>

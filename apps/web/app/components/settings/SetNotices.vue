<script setup lang="ts">
import type { NoticeKind, NotifySettings } from '~/api/types'
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const auth = useAuth()
const inbox = useInbox()
const live = useLive()
const device = usePush()
const { s, save } = useSettings()
const { busy, act } = useAct()
device.load()

// ─── Это устройство ───
const WHY: Record<PushBarrier, string> = { ios: 'push.ios', http: 'push.http', none: 'settings.noticesNo', denied: 'settings.noticesDenied' }
const on = computed({
  get: () => !!device.mine,
  set: v => act(async () => {
    if (!v) await device.remove(device.mine!.id)
    else if (!await device.enable()) { if (device.barrier === 'denied') ui.toast(t('settings.noticesDenied'), { long: true }) }
  }),
})
const check = () => act(async () => {
  const r = await device.test()
  ui.toast(r.ok ? t('push.sent') : t('push.failed', { why: r.error }), { long: !r.ok })
  if (!r.ok) await device.load()
})
/** Прежний способ — пока сайт открыт. Остаётся со старым сервером и у тех, кто его включил */
const near = computed({
  get: () => live.popups && Notification.permission === 'granted',
  set: async (v) => {
    const ok = v && (Notification.permission === 'granted' || await Notification.requestPermission() === 'granted')
    live.popups = ok
    if (v && !ok) ui.toast(t('settings.noticesDenied'), { long: true })
  },
})
const nearShown = computed(() => 'Notification' in window && Notification.permission !== 'denied' && !device.mine && (device.old || near.value))

// ─── О чём и когда ───
const wishes = computed<NotifySettings>(() => ({ off: [], quiet: null, ...s.value.notify }))
const topics = computed(() => PUSH_TOPICS.filter(x => (!x.role || auth.has(x.role)) && (auth.requestsOn || !['mine', 'request'].includes(x.id))))
const wants = (kinds: NoticeKind[]) => kinds.some(k => !wishes.value.off.includes(k))
const set = (patch: Partial<NotifySettings>) => save({ notify: { ...wishes.value, ...patch } })
const quiet = computed({ get: () => !!wishes.value.quiet, set: v => set({ quiet: v ? hours('23:00', '08:00') : null }) })
const hours = (from: string, to: string) => ({ from, to, zone: Intl.DateTimeFormat().resolvedOptions().timeZone, offset: -new Date().getTimezoneOffset() })
const setHour = (k: 'from' | 'to', e: Event) => { const v = (e.target as HTMLInputElement).value; if (v) set({ quiet: { ...hours(wishes.value.quiet!.from, wishes.value.quiet!.to), [k]: v } }) }

</script>

<template>
  <section class="sect">
    <template v-if="!device.old">
      <SetRow id="here" :name="$t('push.here')" :note="$t(device.barrier && !device.mine ? WHY[device.barrier] : 'push.hereNote')"><Toggle v-if="device.mine || (device.state && !device.barrier)" v-model="on" :label="$t('push.here')" :disabled="busy" /></SetRow>
      <SetRow v-if="device.mine" id="check" :name="$t('push.check')" :note="device.mine.error ? $t('push.failed', { why: device.mine.error }) : $t('push.checkNote')"><button type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="check">{{ $t('push.checkDo') }}</button></SetRow>
    </template>
    <SetRow v-if="nearShown" id="browser" :name="$t('settings.browserNotices')" :note="$t('settings.browserNoticesNote')"><Toggle v-model="near" :label="$t('settings.browserNotices')" /></SetRow>
    <NuxtLink class="btn btn--ghost mt-5" to="/notifications"><Ic n="ph:bell" /><span>{{ $t('settings.noticesAll') }}</span><span v-if="inbox.unread" class="count">{{ inbox.unread }}</span></NuxtLink>
  </section>
  <template v-if="device.state?.devices.length">
    <section id="set-about" class="sect"><h2 class="sect__title">{{ $t('push.about') }}</h2><p class="sect__lead">{{ $t('push.aboutNote') }}</p>
      <SetRow v-for="x in topics" :id="`topic-${x.id}`" :key="x.id" :name="$t(`push.topic.${x.id}`)"><Toggle :model-value="wants(x.kinds)" :label="$t(`push.topic.${x.id}`)" @update:model-value="set({ off: withTopic(wishes.off, x.kinds, $event) })" /></SetRow>
    </section>
    <section class="sect"><h2 class="sect__title">{{ $t('push.when') }}</h2>
      <SetRow id="quiet" :name="$t('push.quiet')" :note="$t('push.quietNote')"><Toggle v-model="quiet" :label="$t('push.quiet')" /></SetRow>
      <SetRow v-if="wishes.quiet" id="hours" :name="$t('push.hours')"><span class="set__end"><input class="input input--sm hours" type="time" required :value="wishes.quiet.from" :aria-label="$t('push.from')" @change="setHour('from', $event)"><span aria-hidden="true">–</span><input class="input input--sm hours" type="time" required :value="wishes.quiet.to" :aria-label="$t('push.to')" @change="setHour('to', $event)"></span></SetRow>
    </section>
    <section id="set-pushed" class="sect"><h2 class="sect__title mb-3!">{{ $t('push.devices') }}</h2>
      <div class="lines"><div v-for="d in device.state.devices" :key="d.id" class="line"><Ic class="line__ic" :n="deviceIcon(d.platform)" /><span class="line__main"><span class="line__name">{{ d.name }}</span><span class="line__meta">{{ d.current ? $t('settings.thisDevice') : fmt.ago(d.lastSeenAt) }}</span><span v-if="d.error" class="line__meta text-danger!">{{ $t('push.failed', { why: d.error }) }}</span></span><button v-if="!d.current" type="button" class="btn btn--text" :disabled="busy" :aria-label="`${$t('push.remove')}: ${d.name}`" @click="act(() => device.remove(d.id))">{{ $t('push.remove') }}</button></div></div>
    </section>
  </template>
</template>

<style scoped>
.hours { width: 112px; text-align: center; font-feature-settings: "tnum"; }
</style>

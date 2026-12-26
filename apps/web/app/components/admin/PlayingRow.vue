<script setup lang="ts">
import type { NowPlaying } from '~/api/types'
import { api } from '~/api/client'
// Чей-то просмотр: что идёт, как отдаётся, остановить или написать
const props = defineProps<{ p: NowPlaying, /** на странице самого человека имя лишнее */ own?: boolean }>()
const emit = defineEmits<{ stopped: [] }>()
const { t } = useI18n()
const ui = useUi()
const { busy, act } = useAct()
const how = computed(() => (props.p.video === 'transcode' ? t('player.does.video.transcode') : props.p.audio === 'transcode' ? t('player.does.audio.transcode') : t('admin.direct')))
const mode = ref<'' | 'stop' | 'say'>('')
const open = computed({ get: () => !!mode.value, set: (o) => { if (!o) mode.value = '' } })
const text = ref('')
function ask(m: 'stop' | 'say') { text.value = ''; mode.value = m }
const send = () => act(async () => {
  const say = text.value.trim()
  if (mode.value === 'stop') { await api.del(`/admin/playing/${props.p.id}`, undefined, say ? { message: say } : {}); emit('stopped') }
  else await api.post(`/admin/playing/${props.p.id}/message`, { text: say })
  ui.toast(t(mode.value === 'stop' ? 'ovw.stopped' : 'ovw.said', { name: props.p.user.name }))
  mode.value = ''
})
const menu = (el: Element) => ui.openMenu(`${props.p.user.name}: ${props.p.title}`, [
  { icon: 'ph:chat-text', label: t('ovw.say'), act: () => ask('say') },
  { icon: 'ph:pulse', label: t('flow.open'), act: () => navigateTo(`/admin/flow/${props.p.id}`) },
  { icon: 'ph:user', label: t('ovw.person'), act: () => navigateTo(`/admin/people/${props.p.user.id}`) },
  { icon: 'ph:stop', label: t('ovw.stop'), danger: true, act: () => ask('stop') },
], el)
</script>

<template>
  <div class="line now">
    <NuxtLink class="now__img" :to="`/title/${p.titleId}`" tabindex="-1" aria-hidden="true"><Art :src="p.posterUrl" :w="120" title="" /></NuxtLink>
    <span class="line__main"><span class="line__name">{{ p.title }}<template v-if="p.episode"> · {{ p.episode }}</template></span>
      <span class="line__meta text-fg-2!"><Dots :parts="[!own && p.user.name, p.device || p.platform, p.paused && $t('ovw.paused')]" /></span>
      <span class="line__meta" :title="p.why ?? undefined"><Dots :parts="[how, p.why, p.height && `${p.height}p`, p.bitrate && $t('ovw.mbit', { n: Math.round(p.bitrate / 1e6) })]" /></span>
      <span class="now__time"><span class="progress"><i :style="{ width: `${Math.min(100, (p.positionMs / Math.max(1, p.durationMs)) * 100)}%` }" /></span><span>{{ clock(p.positionMs) }} / {{ clock(p.durationMs) }}</span></span></span>
    <button type="button" class="icon-btn" :aria-label="$t('act.moreTitle', { title: p.user.name })" @click="menu($event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button>
    <Modal v-model:open="open" :title="$t(mode === 'say' ? 'ovw.sayTitle' : 'ovw.stopQ', { name: p.user.name })">
      <form class="form" @submit.prevent="send">
        <label class="field"><span class="field__label">{{ $t(mode === 'say' ? 'ovw.text' : 'ovw.textMaybe') }}</span><input v-model="text" class="input" maxlength="200" :placeholder="$t('ovw.textHint')"></label>
        <div class="form__actions"><button class="btn" :class="mode === 'say' ? 'btn--play' : 'btn--danger'" :disabled="busy || (mode === 'say' && !text.trim())">{{ $t(mode === 'say' ? 'ovw.send' : 'ovw.stop') }}</button><button type="button" class="btn btn--text" @click="open = false">{{ $t('act.cancel') }}</button></div>
      </form>
    </Modal>
  </div>
</template>

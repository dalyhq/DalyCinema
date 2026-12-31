<script setup lang="ts">
const auth = useAuth()
const route = useRoute()
// Смена языка интерфейса — и у подписей дорожек, которые отдаёт сервер, ничего не меняет
useHead({ titleTemplate: t => (t ? `${t} — DalyCinema` : 'DalyCinema') })
useHead({ htmlAttrs: { class: computed(() => [route.path.startsWith('/watch/') && 'is-player', auth.me?.settings.reduceMotion && 'is-calm'].filter(Boolean).join(' ')) } })
// Свои стили сервера: пишет администратор, чистит сервер
useHead({ style: computed(() => (auth.methods?.branding?.css ? [{ key: 'branding', innerHTML: auth.methods.branding.css }] : [])) })
// Пульт и живые уведомления нужны и в плеере, а он без общей раскладки
const live = useLive()
const push = usePush()
watch(() => auth.me?.roles.length, (n) => { if (n) { live.connect(); push.start() } }, { immediate: true })
useArrows()
</script>

<template>
  <div v-if="auth.offline" class="gate">
    <StateBlock :title="$t('err.serverDown')" :text="$t('err.serverDownText')">
      <button class="btn btn--ghost" type="button" @click="auth.load()"><Ic n="ph:arrow-clockwise" /><span>{{ $t('act.retry') }}</span></button>
    </StateBlock>
  </div>
  <NuxtLayout v-else><NuxtPage :page-key="r => r.path.startsWith('/admin') ? 'admin' : r.path.startsWith('/watch/') ? 'watch' : r.path.startsWith('/settings') ? 'settings' : r.path" /></NuxtLayout>
  <ToastHost />
  <MenuHost />
  <ScoreHost />
  <ProblemHost v-if="auth.me?.problems" />
  <SafetyHost v-if="auth.me?.safety" />
</template>

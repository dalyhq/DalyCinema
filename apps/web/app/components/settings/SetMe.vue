<script setup lang="ts">
const auth = useAuth()
const problem = useProblem()
const { bind } = useSettings()
const share = bind('shareProblems')
const moving = ref(false)
const fmt = useFmt()
const seen = computed(() => auth.me?.privacy?.adminsSeeHistory)
</script>

<template>
  <section id="set-account" class="sect"><div class="line border-b border-hair"><span class="avatar"><Face :name="auth.me!.name" :src="auth.me!.avatarUrl" /></span><span class="line__main"><span class="line__name">{{ auth.me!.name }}</span><span class="line__meta"><Dots :parts="[auth.me!.email ?? auth.me!.login, auth.me!.guest && auth.me!.accessUntil ? $t('acct.guest', { date: fmt.date(auth.me!.accessUntil, { day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' }) }) : auth.me!.roles.map(r => $t(`role.${r}`)).join(', ')]" /></span></span><button type="button" class="btn btn--text" @click="auth.logout()">{{ $t('nav.logout') }}</button></div></section>
  <SetPassword />
  <section v-if="auth.me!.privacy" id="set-privacy" class="sect"><h2 class="sect__title">{{ $t('settings.privacy') }}</h2>
    <ul class="lines"><li class="line"><Ic :n="seen ? 'ph:eye' : 'ph:eye-slash'" class="line__ic" /><span class="line__main"><span class="line__name">{{ $t(seen ? 'settings.historySeen' : 'settings.historyHidden') }}</span><span class="line__meta whitespace-normal">{{ $t(seen ? 'settings.historySeenNote' : 'settings.historyHiddenNote') }}</span></span></li></ul></section>
  <section id="set-lists" class="sect"><div class="lines"><button type="button" class="line line--btn" @click="moving = true"><Ic n="ph:arrows-left-right" class="line__ic" /><span class="line__main"><span class="line__name">{{ $t('lists.title') }}</span></span><Ic n="ph:caret-right" class="line__ic text-base!" /></button></div><ListsDialog v-model:open="moving" /></section>
  <section v-if="problem.can" id="set-problem" class="sect"><div class="lines"><button type="button" class="line line--btn" @click="problem.open = true"><Ic n="ph:bug" class="line__ic" /><span class="line__main"><span class="line__name">{{ $t('problem.act') }}</span></span><Ic n="ph:caret-right" class="line__ic text-base!" /></button></div>
    <SetRow v-if="auth.me!.problems === 'developers'" id="shareProblems" :name="$t('problem.share')" :note="$t(auth.me!.errors ? 'problem.shareErrors' : 'problem.shareNote')"><Toggle :model-value="share !== false" :label="$t('problem.share')" @update:model-value="share = $event" /></SetRow></section>
  <section class="sect"><NuxtLink class="btn btn--ghost" to="/activity"><Ic n="ph:chart-bar" /><span>{{ $t('nav.activity') }}</span></NuxtLink></section>
  <SetLeave />
  <LegalLinks class="sect" />
</template>

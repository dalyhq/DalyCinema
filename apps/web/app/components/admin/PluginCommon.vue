<script setup lang="ts">
import type { Plugin } from '~/api/types'
import { api } from '~/api/client'
// Общий аккаунт плагина, приложение для входа через сайт и люди со своими аккаунтами
const props = defineProps<{ p: Plugin, patch: (body: object) => Promise<Plugin> }>()
const emit = defineEmits<{ done: [p: Plugin | null] }>()
const { t } = useI18n()
const ui = useUi()
const { busy, act } = useAct()
const base = computed(() => `/admin/plugins/${props.p.id}`)
const shares = computed(() => props.p.signIn && props.p.signIn.for !== 'own')
const app = ref({ id: props.p.oauth?.clientId ?? '', secret: '' })
const saveApp = () => act(async () => { emit('done', await props.patch({ oauthApp: app.value })); app.value.secret = '' }, t('admin.saved'))
const copy = async () => { await navigator.clipboard.writeText(props.p.oauth!.redirect); ui.toast(t('acct.copied')) }
const check = () => act(async () => { const r = await api.post<{ ok: boolean, error?: string | null }>(`${base.value}/test`); ui.toast(r.ok ? t('acct.works') : r.error || t('err.common')); emit('done', null) })
</script>

<template>
  <section v-if="p.signIn || p.personal" class="sect">
    <template v-if="p.oauth && !p.oauth.own"><h2 class="sect__title">{{ $t('trial.app') }}</h2><p class="sect__lead">{{ $t('trial.appNote') }}</p>
      <div class="field max-w-[520px] mb-4"><span class="field__label">{{ $t('trial.redirect') }}</span><span class="flex items-center gap-2"><code class="min-w-0 flex-1 text-[13px] text-fg-2 wrap-anywhere">{{ p.oauth.redirect }}</code><button type="button" class="icon-btn" :aria-label="$t('acct.copy')" @click="copy"><Ic n="ph:copy" /></button></span></div>
      <form class="form mb-8 max-w-[520px]" @submit.prevent="saveApp"><label class="field"><span class="field__label">client_id</span><input v-model="app.id" class="input" autocomplete="off" spellcheck="false"></label><label class="field"><span class="field__label">client_secret</span><input v-model="app.secret" class="input" type="password" autocomplete="off" :placeholder="p.oauth.clientId ? $t('admin.keyKept') : ''"></label><div class="form__actions"><button class="btn btn--ghost" :disabled="busy || (app.id === (p.oauth.clientId ?? '') && !app.secret)">{{ $t('act.save') }}</button></div></form>
    </template>
    <template v-if="shares"><h2 class="sect__title">{{ $t('acct.common') }}</h2><p class="sect__lead">{{ $t(p.personal ? 'acct.commonNote' : 'acct.commonOnly') }}</p>
      <SignIn :key="p.oauth?.clientId ?? ''" class="mb-6" :base="base" :name="p.name" :sign-in="p.signIn!" :hosts="p.hosts" :account="p.account" :no-oauth="!!p.oauth && !p.oauth.clientId" @done="x => emit('done', x as Plugin | null)"><button type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="check">{{ $t('admin.test') }}</button></SignIn>
    </template>
    <AutoRow v-if="p.personal" :name="$t('acct.shares')" :note="$t('acct.sharesNote')" kind="switch" :value="p.sharedAccount ?? true" :save="v => patch({ sharedAccount: v })" />
    <template v-if="p.people?.length"><h2 class="sect__title mt-7">{{ $t('trial.people') }}</h2><p class="sect__lead">{{ $t('trial.peopleNote') }}</p>
      <div class="lines mb-8"><NuxtLink v-for="x in p.people" :key="x.userId" class="line line--btn" :to="`/admin/people/${x.userId}`"><span class="line__main"><span class="line__name">{{ x.name }}</span><span class="line__meta"><Dots :parts="[$t(`acct.mood.${x.state}`), x.watching && $t('trial.tells')]" /></span></span><Ic n="ph:caret-right" class="text-fg-4" /></NuxtLink></div>
    </template>
  </section>
</template>

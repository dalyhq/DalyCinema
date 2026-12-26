<script setup lang="ts">
import type { PluginAccount, PluginLogin, PluginOAuthStart, PluginSignIn } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// Вход на сайт плагина: одно и то же окно у человека в настройках и у администратора для общего аккаунта
const props = defineProps<{ base: string, name: string, signIn: PluginSignIn, hosts: string[], account?: PluginAccount | null, /** вход через сайт ещё не настроен администратором */ noOauth?: boolean }>()
const emit = defineEmits<{ done: [saved: unknown] }>()
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const { busy, act } = useAct()

const ways = computed(() => waysOf(props.signIn))
const on = computed(() => !!props.account && props.account.state !== 'none')
const changing = ref(false)
const shown = computed(() => !on.value || changing.value || props.account?.state === 'login')
const kind = ref<PluginLogin['kind']>((props.account?.way && ways.value.some(w => w.kind === props.account!.way) ? props.account.way : ways.value[0]?.kind) ?? 'password')
const picked = computed(() => ways.value.find(w => w.kind === kind.value))
const blank = () => ({ login: props.account?.login ?? '', password: '', token: '', cookies: '', userAgent: props.account?.userAgent ?? '', code: '' })
const f = ref(blank())
const said = ref<Record<string, string>>({})
const refused = ref('')
const askCode = ref('')
watch([f, kind], () => { said.value = {}; refused.value = '' }, { deep: true })
watch(kind, () => { askCode.value = '' })
const kept = computed(() => on.value && props.account?.way === kind.value)
const ready = computed(() => ({ password: f.value.login.trim() && (f.value.password || (kept.value && f.value.login === props.account?.login)), token: f.value.token.trim() || kept.value, cookie: f.value.cookies.trim() || kept.value } as Record<string, unknown>)[kind.value] && (!askCode.value || f.value.code.trim()))
const taken = shallowRef<CookieTaken | null>(null)

async function save() {
  busy.value = true
  const { login, password, token, cookies, userAgent, code } = f.value
  const own = taken.value?.line === cookies ? taken.value : null
  const body = { way: kind.value, userAgent: userAgent.trim(), ...(kind.value === 'password' && { login, password, ...(askCode.value && { code: code.trim() }) }), ...(kind.value === 'token' && { token }), ...(kind.value === 'cookie' && { cookies, site: own?.host ?? undefined, endsAt: own?.until ? new Date(own.until).toISOString() : undefined }) }
  try {
    const saved = await api.put(`${props.base}/account`, body)
    askCode.value = ''
    changing.value = false
    emit('done', saved)
    ui.toast(t('acct.connectedTo', { name: props.name }))
    await nextTick()
    f.value = blank()
  }
  catch (e) {
    const x = e instanceof ApiFailure ? e : null
    if (x?.code === 'plugin_code') { f.value.code = ''; await nextTick(); askCode.value = x.message || t('acct.codeNote'); await nextTick(); document.querySelector<HTMLElement>('#acct-code')?.focus() }
    else if (x?.field) said.value = { [x.field]: fmt.error(e) }
    else refused.value = fmt.error(e)
  }
  finally { busy.value = false }
}
/** Уходим на сайт в этой же вкладке: всплывающие окна браузеры закрывают */
const viaSite = () => act(async () => {
  const s = await api.post<PluginOAuthStart>(`${props.base}/oauth`, {})
  if (s.userCode) { device.value = s; poll() ; return }
  startTrip({ state: s.state, base: props.base, name: props.name })
  location.href = s.url
})
// Сайт без обратного адреса: код вводят на нём вручную
const device = shallowRef<PluginOAuthStart | null>(null)
let timer: ReturnType<typeof setTimeout> | undefined
function poll() {
  timer = setTimeout(async () => {
    const d = device.value
    if (!d) return
    try {
      const r = await api.post<{ done: boolean }>(`${props.base}/oauth/finish`, { state: d.state })
      if (!r.done) return poll()
      ui.toast(t('acct.connectedTo', { name: props.name }))
      emit('done', null)
    }
    catch (e) { refused.value = fmt.error(e) }
    device.value = null
  }, device.value?.intervalMs ?? 5000)
}
onScopeDispose(() => clearTimeout(timer))

const leaving = ref(false)
const leave = async () => { if (await act(async () => emit('done', await api.del(`${props.base}/account`)), t('acct.gone'))) { leaving.value = false; changing.value = false; f.value = blank() } }
const day = (at: string) => fmt.date(at, { day: 'numeric', month: 'long' })
</script>

<template>
  <div class="grid gap-5">
    <div v-if="on" class="flex flex-wrap items-center gap-x-4 gap-y-2">
      <span class="line__main basis-[200px]"><span class="line__name whitespace-normal!">{{ account!.login || (account!.way ? $t(`acct.with.${account!.way}`) : $t('acct.mood.connected')) }}</span><span class="line__meta">{{ account!.state === 'login' ? account!.error || $t('acct.again') : account!.endsAt ? $t('acct.until', { date: day(account!.endsAt) }) : $t('acct.mood.connected') }}</span></span>
      <span class="flex flex-wrap items-center gap-1 max-[699px]:-ml-2.5"><slot /><button v-if="!shown" type="button" class="btn btn--text" @click="changing = true">{{ $t('acct.change') }}</button><button type="button" class="btn btn--text" :disabled="busy" @click="leaving = true">{{ $t('acct.leave') }}</button></span>
    </div>
    <form v-if="shown && picked" class="form max-w-[520px]" @submit.prevent="save">
      <div v-if="ways.length > 1" class="chips gap-2!" role="radiogroup" :aria-label="$t('acct.how')"><button v-for="w in ways" :key="w.kind" type="button" class="chip px-3.5!" role="radio" :aria-checked="kind === w.kind" @click="kind = w.kind">{{ $t(`acct.way.${w.kind}`) }}</button></div>
      <p v-if="picked.note" class="field__hint wrap-anywhere">{{ picked.note }}</p>
      <template v-if="kind === 'password'">
        <label class="field"><span class="field__label">{{ picked.label || $t('acct.login') }}</span><input v-model="f.login" class="input" autocomplete="off" autocapitalize="none" spellcheck="false" :aria-invalid="!!said.login"><span v-if="said.login" class="err text-[13px]!" role="alert">{{ said.login }}</span></label>
        <label class="field"><span class="field__label">{{ $t('acct.password') }}</span><input v-model="f.password" class="input" type="password" autocomplete="off" :placeholder="kept ? $t('admin.keyKept') : ''" :aria-invalid="!!said.password"><span v-if="said.password" class="err text-[13px]!" role="alert">{{ said.password }}</span></label>
        <label v-if="askCode" class="field"><span class="field__label">{{ $t('acct.code') }}</span><input id="acct-code" v-model="f.code" class="input max-w-[200px]" inputmode="numeric" autocomplete="one-time-code"><span class="field__hint">{{ askCode }}</span></label>
      </template>
      <div v-else-if="kind === 'cookie'" class="field"><span class="field__label">Cookie</span><CookieInput v-model="f.cookies" :label="$t('acct.way.cookie')" :hosts="picked.hosts?.length ? picked.hosts : hosts" :kept="kept" @taken="x => taken = x" /><span v-if="said.cookies" class="err text-[13px]!" role="alert">{{ said.cookies }}</span></div>
      <label v-else-if="kind === 'token'" class="field"><span class="field__label">{{ picked.label || $t('acct.way.token') }}</span><input v-model="f.token" class="input" type="password" autocomplete="off" :placeholder="kept ? $t('admin.keyKept') : ''" :aria-invalid="!!said.token"><span v-if="said.token" class="err text-[13px]!" role="alert">{{ said.token }}</span></label>
      <UserAgentField v-if="kind === 'cookie'" v-model="f.userAgent" :said="said.userAgent" />
      <div v-if="device" class="grid justify-items-start gap-2"><p class="field__hint">{{ $t('acct.deviceNote') }}</p><p class="acct__code">{{ device.userCode }}</p><a class="btn btn--ghost" :href="webLink(device.urlComplete ?? device.url) ?? undefined" target="_blank" rel="noopener noreferrer"><span>{{ $t('acct.deviceOpen', { name }) }}</span><Ic n="ph:arrow-up-right" /></a><p class="line__meta flex items-center gap-2" role="status"><Ic n="ph:circle-notch" class="spin" />{{ $t('acct.deviceWait') }}</p></div>
      <p v-if="refused" class="err wrap-anywhere" role="alert">{{ refused }}</p>
      <div class="form__actions">
        <template v-if="kind === 'oauth'"><p v-if="noOauth" class="field__hint">{{ $t('acct.oauthNone') }}</p><button v-else-if="!device" type="button" class="btn btn--play" :disabled="busy" @click="viaSite"><Ic n="ph:sign-in" /><span>{{ $t('acct.via', { name: picked.label || name }) }}</span></button></template>
        <button v-else class="btn btn--play" :disabled="busy || !ready"><Ic v-if="busy" n="ph:circle-notch" class="spin" /><span>{{ $t(askCode ? 'acct.confirm' : 'acct.connect') }}</span></button>
        <button v-if="changing" type="button" class="btn btn--text" @click="changing = false; f = blank()">{{ $t('act.cancel') }}</button>
      </div>
    </form>
    <Confirm v-model:open="leaving" :title="$t('acct.leaveQ', { name })" :text="$t('acct.leaveText')" :action="$t('acct.leave')" :busy="busy" @confirm="leave" />
  </div>
</template>

<style scoped>
.acct__code { font-size: 28px; font-weight: 600; letter-spacing: .08em; font-feature-settings: "tnum"; user-select: all; }
</style>

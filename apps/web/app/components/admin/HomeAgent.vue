<script setup lang="ts">
import type { HomeAgentState, HomeAgentToken, Indexer, Plugin } from '~/api/types'
import { api } from '~/api/client'
const props = defineProps<{ agent: HomeAgentState, reload: () => Promise<void> }>()
const { t } = useI18n()
const auth = useAuth()
const fmt = useFmt()
const ui = useUi()
const { busy, act } = useAct()

const OS: Record<string, string> = { macos: 'macOS', linux: 'Linux' }
const facts = computed(() => [props.agent.host, props.agent.os && (OS[props.agent.os] ?? props.agent.os), props.agent.version && t('plugin.version', { v: props.agent.version }), props.agent.online && props.agent.tookMs != null && t('homeAgent.took', { n: props.agent.tookMs })])
const state = computed(() => (props.agent.online ? 'online' : props.agent.token?.lastSeenAt ? 'offline' : 'fresh'))
/** Уже подключался: настройка нужна разве что для другого компьютера */
const known = computed(() => state.value !== 'fresh' && !!props.agent.token)
const since = computed(() => (state.value === 'offline' ? t('homeAgent.seen', { ago: fmt.ago(props.agent.token!.lastSeenAt!) }) : state.value === 'fresh' ? t('homeAgent.freshNote') : null))

// ─── Кто через него ходит ───
interface User { key: string, name: string, icon: string | null, ability: string | null, to: string, kind: string, off: boolean }
const { data: users } = useLoad(async (): Promise<User[]> => {
  const [sources, plugins] = await Promise.all([auth.downloadsOn ? api.get<Indexer[]>('/admin/indexers') : [], api.get<Plugin[]>('/admin/plugins')])
  // Источник из плагина — это сам плагин: дважды его не показываем
  return [
    ...sources.filter(i => i.viaAgent && i.kind !== 'plugin').map((i): User => ({ key: i.id, name: i.name, icon: null, ability: i.kind, to: `/admin/sources/${i.id}`, kind: t('adm.hit.source'), off: !i.enabled })),
    ...plugins.filter(p => p.viaAgent).map((p): User => ({ key: p.id, name: p.name, icon: p.icon ?? null, ability: mainAbility(p.provides), to: `/admin/plugins/${p.id}`, kind: t('adm.hit.plugin'), off: !p.enabled })),
  ]
})

// ─── Токен ───
/** Показываем один раз: сервер хранит только отпечаток */
const token = ref('')
const shown = computed({ get: () => !!token.value, set: (o) => { if (!o) token.value = '' } })
const asking = ref<'' | 'new' | 'revoke'>('')
const asks = computed({ get: () => !!asking.value, set: (o) => { if (!o) asking.value = '' } })
const make = () => act(async () => { token.value = (await api.post<HomeAgentToken>('/admin/agent/token')).token; asking.value = ''; await props.reload() })
const revoke = () => act(async () => { await api.del('/admin/agent/token'); asking.value = ''; await props.reload() })
const copy = async (text: string, done: string) => { try { await navigator.clipboard.writeText(text); ui.toast(done) } catch { ui.toast(t('srv.copyFailed')) } }

const SYSTEMS = ['linux', 'mac'] as const
const system = ref<typeof SYSTEMS[number]>('linux')
const LABEL = 'rest.daly.cinema.agent'
const auto = computed(() => (system.value === 'linux'
  ? 'mkdir -p ~/.config/systemd/user\ndalycinema-agent unit > ~/.config/systemd/user/dalycinema-agent.service\nsystemctl --user enable --now dalycinema-agent'
  : `dalycinema-agent unit > ~/Library/LaunchAgents/${LABEL}.plist\nlaunchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/${LABEL}.plist`))
const steps = computed(() => [
  { key: 'install', code: 'cargo install --locked --path crates/agent' },
  { key: 'setup', code: 'dalycinema-agent setup' },
  { key: 'auto', code: auto.value },
])
</script>

<template>
  <div>
    <HubComputer v-if="agent.hub" :hub="agent.hub" shared />
    <h2 v-if="agent.hub && agent.token" class="sect__title mb-3">{{ $t('hub.oldAgent') }}</h2>
    <div v-if="agent.token" class="notice2" role="status">
      <Ic :n="agent.online ? 'ph:house-line' : 'ph:cloud-slash'" />
      <div class="notice2__main"><b>{{ $t(`homeAgent.state.${state}`) }}</b><span v-if="facts.some(Boolean)"><Dots :parts="facts" /></span><span v-if="since">{{ since }}</span><span v-if="agent.online">{{ $t(agent.homeNetwork ? (agent.thisComputer ? 'homeAgent.allOpen' : 'homeAgent.netOpen') : agent.thisComputer ? 'homeAgent.hereOpen' : 'homeAgent.netShut') }}</span></div>
      <button type="button" class="btn btn--text notice2__end" :disabled="busy" @click="asking = 'revoke'">{{ $t('homeAgent.off') }}</button>
    </div>

    <section v-if="agent.token || agent.hub || users?.length" class="sect">
      <h2 class="sect__title">{{ $t('homeAgent.users') }}</h2>
      <p v-if="!users?.length" class="sect__lead">{{ $t('homeAgent.usersNone') }}</p>
      <div v-else class="lines mt-3"><div v-for="u in users" :key="u.key" class="line"><PluginIcon :icon="u.icon" :ability="u.ability" :size="48" /><NuxtLink class="line__main line--btn" :to="u.to"><span class="line__name">{{ u.name }}</span><span class="line__meta"><Dots :parts="[u.kind, u.off && $t('homeAgent.userOff')]" /></span></NuxtLink></div></div>
    </section>

    <component :is="known ? 'details' : 'div'" v-if="!agent.hub" class="mt-10" :class="{ fold: known }">
      <summary v-if="known">{{ $t('homeAgent.other') }}<Ic n="ph:caret-down" /></summary>
      <section class="sect">
        <h2 class="sect__title">{{ $t('homeAgent.app') }}</h2>
        <p class="sect__lead">{{ $t('homeAgent.appNote') }}</p>
        <p class="state__text">{{ $t('homeAgent.appHow') }}</p>
      </section>

      <section class="sect">
        <h2 class="sect__title">{{ $t('homeAgent.cli') }}</h2>
        <p class="sect__lead">{{ $t('homeAgent.cliNote') }}</p>
        <div class="seg -ml-3" role="radiogroup" :aria-label="$t('homeAgent.system')"><button v-for="s in SYSTEMS" :key="s" type="button" role="radio" :aria-checked="system === s" @click="system = s">{{ s === 'linux' ? 'Linux' : 'Mac' }}</button></div>
        <ol class="steps2">
          <li v-for="s in steps" :key="s.key">
            <p class="state__text">{{ $t(`homeAgent.step.${s.key}`) }}</p>
            <button v-if="s.key === 'setup'" type="button" class="btn btn--ghost btn--sm justify-self-start" :disabled="busy" @click="agent.token ? asking = 'new' : make()"><Ic n="ph:key" /><span>{{ $t(agent.token ? 'homeAgent.tokenNew' : 'homeAgent.tokenMake') }}</span></button>
            <div class="steps2__code"><pre class="codeline" tabindex="0">{{ s.code }}</pre><button type="button" class="icon-btn" :aria-label="`${$t('inv.copy')}: ${$t(`homeAgent.step.${s.key}`)}`" @click="copy(s.code, $t('homeAgent.copied'))"><Ic n="ph:copy" /></button></div>
          </li>
        </ol>
      </section>
    </component>

    <Modal v-model:open="shown" :title="$t('homeAgent.tokenReady')">
      <div class="form"><p class="state__text">{{ $t('homeAgent.tokenOnce') }}</p><input class="input font-mono text-[14px]!" readonly :value="token" :aria-label="$t('homeAgent.token')" @focus="($event.target as HTMLInputElement).select()"><div class="form__actions"><button type="button" class="btn btn--play" @click="copy(token, $t('homeAgent.tokenCopied'))"><Ic n="ph:copy" /><span>{{ $t('inv.copy') }}</span></button><button type="button" class="btn btn--text" @click="shown = false">{{ $t('srv.saved') }}</button></div></div>
    </Modal>
    <Confirm v-model:open="asks" :title="$t(asking === 'new' ? 'homeAgent.newQ' : 'homeAgent.offQ')" :text="$t(asking === 'new' ? 'homeAgent.newText' : 'homeAgent.offText')" :action="$t(asking === 'new' ? 'homeAgent.tokenNew' : 'homeAgent.off')" :busy="busy" @confirm="asking === 'new' ? make() : revoke()" />
  </div>
</template>

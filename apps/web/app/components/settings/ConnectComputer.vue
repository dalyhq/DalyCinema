<script setup lang="ts">
import type { AgentProgram, OwnAgents } from '~/api/types'
import { api } from '~/api/client'
// Шаги: приложение для Mac берёт токен само, программе на другом компьютере хватает короткого кода
const props = defineProps<{ state: OwnAgents, reload: () => Promise<void> }>()
defineEmits<{ done: [] }>()
const { t, locale } = useI18n()
const ui = useUi()
const { busy, act } = useAct()

const system = ref<AgentSystem>(systemHere(navigator.userAgent))
const programs = computed(() => props.state.programs.filter(p => p.os === system.value))
const arch = ref<AgentProgram['arch']>('x86_64')
const program = computed(() => programs.value.find(p => p.arch === arch.value) ?? programs.value[0] ?? null)

const code = ref<{ code: string, expiresAt: string } | null>(null)
const renew = () => act(async () => { code.value = await api.post('/me/agents/code') })
watch(system, (s) => { if (s !== 'mac' && !code.value) renew() }, { immediate: true })
const till = computed(() => code.value && new Date(code.value.expiresAt).toLocaleTimeString(locale.value, { hour: '2-digit', minute: '2-digit' }))
const cmd = computed(() => (system.value === 'mac' || !code.value ? null : agentCommands(system.value, program.value, location.origin, code.value.code)))
const safe = agentReaches(location.origin)

// Кто появился, пока окно открыто, — тот и подключился
const known = new Set(props.state.computers.map(c => c.id))
const fresh = computed(() => props.state.computers.find(c => !known.has(c.id)) ?? null)
useIntervalFn(() => { props.reload() }, 2000)
const copy = async (text: string) => { try { await navigator.clipboard.writeText(text); ui.toast(t('ownAgent.copied')) } catch { ui.toast(t('srv.copyFailed')) } }
</script>

<template>
  <div class="connect">
    <div class="seg -ml-3" role="radiogroup" :aria-label="$t('ownAgent.system')"><button v-for="s in AGENT_SYSTEMS" :key="s" type="button" role="radio" :aria-checked="system === s" @click="system = s">{{ AGENT_SYSTEM_NAMES[s] }}</button></div>
    <p v-if="!safe" class="state__text">{{ $t('ownAgent.http') }}</p>
    <p v-else-if="system === 'mac'" class="state__text">{{ $t('ownAgent.mac') }}</p>
    <ol v-else-if="cmd" class="steps2">
      <li>
        <p class="state__text">{{ $t(!program ? 'ownAgent.build' : system === 'windows' ? 'ownAgent.get' : 'ownAgent.getRun') }}</p>
        <div v-if="programs.length > 1" class="seg -ml-3" role="radiogroup" :aria-label="$t('ownAgent.system')"><button v-for="p in programs" :key="p.arch" type="button" role="radio" :aria-checked="program === p" @click="arch = p.arch">{{ $t(`ownAgent.chip.${p.arch}`) }}</button></div>
        <a v-if="program && system === 'windows'" class="btn btn--ghost btn--sm justify-self-start" :href="agentFile(program.file)" download><Ic n="ph:download-simple" /><span>{{ program.file }}</span></a>
        <CodeLine v-if="cmd.get" :code="cmd.get" @copy="copy" />
      </li>
      <li>
        <p class="state__text">{{ $t(system === 'windows' ? 'ownAgent.pairWin' : 'ownAgent.pair') }}</p>
        <CodeLine :code="cmd.pair" @copy="copy" />
        <p class="field__hint">{{ $t('ownAgent.till', { time: till }) }} <button type="button" class="link" :disabled="busy" @click="renew">{{ $t('ownAgent.renew') }}</button></p>
      </li>
      <li>
        <p class="state__text">{{ $t('ownAgent.run') }}</p>
        <CodeLine :code="cmd.run" @copy="copy" />
        <p class="field__hint">{{ $t('ownAgent.auto2') }}</p>
        <CodeLine :code="cmd.auto" @copy="copy" />
      </li>
    </ol>
    <div v-if="safe" class="connect__end" role="status"><Ic :n="fresh?.online ? 'ph:check' : 'ph:laptop'" /><span>{{ !fresh ? $t('ownAgent.wait') : $t(fresh.online ? 'ownAgent.done' : 'ownAgent.paired', { name: fresh.name }) }}</span><button v-if="fresh?.online" type="button" class="btn btn--play" @click="$emit('done')">{{ $t('ownAgent.ready') }}</button></div>
  </div>
</template>

<style scoped>
.connect { display: grid; gap: 16px; min-width: 0; }
.connect__end { display: flex; align-items: center; gap: 12px; min-height: 48px; padding-top: 14px; border-top: 1px solid var(--hair); font-size: 14px; color: var(--text-2); }
.connect__end span { flex: 1; min-width: 0; }
</style>

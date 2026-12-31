<script setup lang="ts">
import type { HubMoved, HubState } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// DalyHub: один вход на все приложения Daly. Подключают кодом, который выдаёт сам Хаб
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const auth = useAuth()
const { data, error, reload } = useLoad(() => api.get<HubState>('/admin/hub'))
const { old } = useOldServer(error)
const { busy, act } = useAct()

const form = reactive({ url: '', code: '' })
const wrong = ref<{ field: string, text: string } | null>(null)
const FIELDS: Record<string, string> = { bad_url: 'url', bad_code: 'code', hub_unreachable: 'url' }
async function pair() {
  wrong.value = null
  busy.value = true
  try {
    data.value = await api.post<HubState>('/admin/hub/pair', { ...form })
    form.code = ''
    // Кнопка входа теперь ведёт в Хаб
    await auth.load()
  }
  catch (e) { wrong.value = { field: e instanceof ApiFailure ? FIELDS[e.code] ?? '' : '', text: fmt.error(e) } }
  busy.value = false
}

const hub = computed(() => data.value?.hub ?? null)
const byEnv = computed(() => data.value?.source === 'env')
const status = computed(() => (!hub.value ? '' : hub.value.state === 'ok' ? t('hub.state.ok') : t(`hub.state.${hub.value.state}`, { ago: hub.value.lastSeenAt ? fmt.ago(hub.value.lastSeenAt) : '—' })))
const computer = computed(() => hub.value && { name: hub.value.name, url: hub.value.url, known: !!data.value!.agent, computer: data.value!.agent?.shared ?? null })

const move = (from: string) => act(async () => {
  const r = await api.post<HubMoved>('/admin/hub/move', { from })
  ui.toast(t('hub.moved', r.moved))
  await reload()
})

const leaving = ref(false)
const back = ref(true)
const moved = computed(() => data.value?.moved ?? [])
const formerNames = computed(() => moved.value.map(m => hostOf(m.issuer)).join(', '))
const leave = () => act(async () => {
  await api.del(`/admin/hub?moveBack=${back.value && !!moved.value.length}`)
  leaving.value = false
  await Promise.all([reload(), auth.load()])
})
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.hub') }}</h1></div>
    <StateBlock v-if="old" icon="ph:house-simple" :title="$t('ovw.old')" :text="$t('ovw.oldText')" />
    <ErrorBlock v-else-if="error && !data" :error="error" @retry="reload" />
    <template v-else-if="data && !hub">
      <p class="sect__lead">{{ $t('hub.lead') }}</p>
      <form class="form max-w-[440px]" @submit.prevent="pair">
        <label class="field"><span class="field__label">{{ $t('hub.url') }}</span><input v-model.trim="form.url" class="input" type="url" inputmode="url" autocomplete="off" autocapitalize="none" spellcheck="false" placeholder="https://hub.example.com" :aria-invalid="wrong?.field === 'url'" required><span v-if="wrong?.field === 'url'" class="err" role="alert">{{ wrong.text }}</span></label>
        <label class="field"><span class="field__label">{{ $t('hub.code') }}</span><input v-model.trim="form.code" class="input font-mono" autocomplete="off" autocapitalize="characters" spellcheck="false" placeholder="PAIR-XXXX-XXXX" :aria-invalid="wrong?.field === 'code'" required><span v-if="wrong?.field === 'code'" class="err" role="alert">{{ wrong.text }}</span></label>
        <p v-if="wrong && !wrong.field" class="err" role="alert">{{ wrong.text }}</p>
        <div class="form__actions"><button class="btn btn--play" :disabled="busy || !form.url || !form.code">{{ $t('hub.connect') }}</button></div>
      </form>
    </template>
    <template v-else-if="data && hub">
      <div class="notice2" role="status">
        <Ic :n="hub.state === 'ok' ? 'ph:check-circle' : 'ph:warning-circle'" />
        <div class="notice2__main"><b>{{ hub.name }}</b><span>{{ status }}</span></div>
        <a class="btn btn--text notice2__end" :href="hub.url" target="_blank" rel="noopener"><span>{{ $t('hub.open') }}</span><Ic n="ph:arrow-square-out" /></a>
      </div>

      <section v-if="data.former.length" class="sect">
        <h2 class="sect__title">{{ $t('hub.people') }}</h2>
        <div v-for="f in data.former" :key="f.issuer" class="set"><span class="set__main"><span class="set__name">{{ hostOf(f.issuer) }}</span><span class="set__note">{{ $t(`hub.who.${formerNote(f)}`, { known: movable(f), n: f.people, twins: f.conflicts }, f.people) }}</span></span><button v-if="movable(f)" type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="move(f.issuer)">{{ $t('hub.move') }}</button></div>
      </section>

      <section v-if="computer && (computer.known || hub.state === 'ok')" class="sect"><h2 class="sect__title mb-3">{{ $t('hub.computer') }}</h2><HubComputer :hub="computer" shared /></section>

      <p v-if="byEnv" class="sect__lead mt-8">{{ $t('hub.byEnv') }}</p>
      <button v-else type="button" class="btn btn--text mt-8 px-0!" :disabled="busy" @click="leaving = true">{{ $t('hub.leave') }}</button>
      <Confirm v-model:open="leaving" :title="$t('hub.leaveQ', { name: hub.name })" :text="$t('hub.leaveText')" :action="$t('hub.leave')" :busy="busy" @confirm="leave">
        <label v-if="moved.length" class="mt-5 flex cursor-pointer items-center gap-3"><Check v-model="back" :label="$t('hub.back', { name: formerNames })" /><span>{{ $t('hub.back', { name: formerNames }) }}</span></label>
      </Confirm>
    </template>
  </div>
</template>

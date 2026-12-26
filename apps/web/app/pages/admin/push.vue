<script setup lang="ts">
import type { PushAdmin } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// Уведомления на устройства: сайту ничего не нужно, приложениям — ключ Apple
const { t } = useI18n()
const fmt = useFmt()
const { data, error, reload } = useLoad(() => api.get<PushAdmin>('/admin/push'))
const { old } = useOldServer(error)
const { busy, act } = useAct()

const form = ref<{ key: string, keyId: string, teamId: string } | null>(null)
const open = computed({ get: () => !!form.value, set: (o) => { if (!o) form.value = null } })
const wrong = ref<{ field: string, text: string } | null>(null)
const edit = () => { wrong.value = null; form.value = { key: '', keyId: data.value?.key?.keyId ?? '', teamId: data.value?.key?.teamId ?? '' } }
async function file(e: Event) {
  const f = (e.target as HTMLInputElement).files?.[0]
  if (!f || !form.value) return
  form.value.key = await f.text()
  // Apple называет файл по номеру ключа
  form.value.keyId ||= f.name.match(/^AuthKey_([A-Z0-9]{10})\.p8$/)?.[1] ?? ''
}
async function save() {
  wrong.value = null
  busy.value = true
  try { await api.put('/admin/push/apple', form.value!); form.value = null; await reload() }
  catch (e) { wrong.value = { field: e instanceof ApiFailure ? e.field ?? '' : '', text: fmt.error(e) } }
  busy.value = false
}
const asking = ref(false)
const remove = () => act(async () => { await api.del('/admin/push/apple'); asking.value = false; await reload() })
const FIELDS = ['keyId', 'teamId'] as const
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.push') }}</h1></div>
    <StateBlock v-if="old" icon="ph:bell" :title="$t('ovw.old')" :text="$t('ovw.oldText')" />
    <ErrorBlock v-else-if="error && !data" :error="error" @retry="reload" />
    <template v-else-if="data">
      <section class="sect"><h2 class="sect__title">{{ $t('apns.site') }}</h2><p class="sect__lead">{{ $t('apns.siteNote') }}</p>
        <SetRow id="web" :name="$t('apns.devices')"><span class="set__end tabular-nums">{{ data.web }}</span></SetRow></section>
      <section class="sect"><h2 class="sect__title">{{ $t('apns.apps') }}</h2><p class="sect__lead">{{ $t(data.key ? 'apns.appsOn' : 'apns.appsOff') }}</p>
        <template v-if="data.key">
          <SetRow id="apple" :name="$t('apns.devices')"><span class="set__end tabular-nums">{{ data.apple }}</span></SetRow>
          <SetRow id="key" :name="$t('apns.key')" :note="t('apns.keyOf', { key: data.key.keyId, team: data.key.teamId })"><span class="set__end"><button type="button" class="btn btn--text" @click="asking = true">{{ $t('act.delete') }}</button><button type="button" class="btn btn--ghost btn--sm" @click="edit">{{ $t('apns.replace') }}</button></span></SetRow>
          <p v-if="data.key.error" class="err mt-3" role="status">{{ data.key.error }}</p>
        </template>
        <button v-else type="button" class="btn btn--ghost" @click="edit"><Ic n="ph:key" /><span>{{ $t('apns.add') }}</span></button>
      </section>
    </template>

    <Modal v-model:open="open" :title="$t('apns.key')">
      <form v-if="form" class="form" @submit.prevent="save">
        <p class="field__hint">{{ $t('apns.how') }}</p>
        <div class="field"><label class="field__label" for="p8">{{ $t('apns.file') }}</label><textarea id="p8" v-model="form.key" class="input font-mono text-[13px]!" rows="4" autocomplete="off" spellcheck="false" placeholder="-----BEGIN PRIVATE KEY-----" :aria-invalid="wrong?.field === 'key'" /><span v-if="wrong?.field === 'key'" class="err" role="alert">{{ wrong.text }}</span>
          <label class="btn btn--text justify-self-start px-0!"><Ic n="ph:file-arrow-up" /><span>{{ $t('apns.pick') }}</span><input class="sr-only" type="file" accept=".p8" @change="file"></label></div>
        <div class="form__row"><label v-for="f in FIELDS" :key="f" class="field"><span class="field__label">{{ $t(`apns.${f}`) }}</span><input v-model="form[f]" class="input" maxlength="10" autocomplete="off" autocapitalize="characters" spellcheck="false" :aria-invalid="wrong?.field === f"><span v-if="wrong?.field === f" class="err" role="alert">{{ wrong.text }}</span></label></div>
        <p v-if="wrong && !wrong.field" class="err" role="alert">{{ wrong.text }}</p>
        <div class="form__actions"><button class="btn btn--play" :disabled="busy || !form.key.trim() || !form.keyId.trim() || !form.teamId.trim()">{{ $t('act.save') }}</button></div>
      </form>
    </Modal>
    <Confirm v-model:open="asking" :title="$t('apns.removeQ')" :text="$t('apns.removeText')" :action="$t('act.delete')" :busy="busy" @confirm="remove" />
  </div>
</template>

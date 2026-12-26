<script setup lang="ts">
import type { BackupState, ImportPlan, ScheduleRow } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const { t, te } = useI18n()
const fmt = useFmt()
const { field } = useFieldName()
const { data, error, reload } = useLoad(() => api.get<BackupState>('/admin/backup'))
const { old } = useOldServer(error)
const { data: auto } = useLoad(async () => (await api.get<ScheduleRow[]>('/admin/schedule')).find(r => r.key === 'backup') ?? null)
useIntervalFn(() => { if (data.value?.state === 'running') reload() }, 1500)
const { busy, act } = useAct()
const make = () => act(async () => { await api.post('/admin/backup'); await reload() })

// Восстанавливают на сервере, а не отсюда: сайт в это время остановлен
const commands = computed(() => {
  const dc = 'docker compose'
  return [`${dc} stop app`, `${dc} run --rm -v "$PWD:/restore:ro" app dalycinema restore "/restore/${t('srv.restoreFile')}.dcbackup" --replace`, `${dc} up -d`].join('\n')
})
const ui = useUi()
async function copy() {
  try { await navigator.clipboard.writeText(commands.value); ui.toast(t('srv.copied')) }
  catch { ui.toast(t('srv.copyFailed')) }
}

// ─── Перенос настроек: сначала показываем, что изменится ───
const input = useTemplateRef<HTMLInputElement>('input')
const file = shallowRef<unknown>(null)
const fileName = ref('')
const plan = shallowRef<ImportPlan | null>(null)
const problem = ref('')
const reading = ref(false)
const open = computed({ get: () => !!plan.value, set: (o) => { if (!o) plan.value = null } })
const useful = computed(() => plan.value?.changes.filter(c => c.action !== 'skip') ?? [])
const same = computed(() => (plan.value?.changes.length ?? 0) - useful.value.length)
async function choose(e: Event) {
  const el = e.target as HTMLInputElement
  const f = el.files?.[0]
  el.value = ''
  if (!f) return
  problem.value = ''
  reading.value = true
  try {
    if (f.size > 2_000_000) throw new ApiFailure(400, 'big', t('srv.notSettings'))
    try { file.value = JSON.parse(await f.text()) }
    catch { throw new ApiFailure(400, 'json', t('srv.notSettings')) }
    if ((file.value as { format?: string } | null)?.format !== 'dalycinema-settings') throw new ApiFailure(400, 'json', t('srv.notSettings'))
    fileName.value = f.name
    plan.value = await api.post<ImportPlan>('/admin/settings/import', file.value, { dry: true })
  }
  catch (err) { problem.value = fmt.error(err) }
  reading.value = false
}
const settings = useServerSettings()
const apply = () => act(async () => { await api.post('/admin/settings/import', file.value); plan.value = null; file.value = null; settings.load() }, t('srv.imported'))
const ICON = { add: 'ph:plus', change: 'ph:arrows-left-right' }
const kindName = (k: string) => { const key = `srv.carry.${k}`; return te(key) ? t(key) : k }
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.backup') }}</h1></div>
    <StateBlock v-if="old" icon="ph:floppy-disk" :title="$t('ovw.old')" :text="$t('ovw.oldText')" />
    <ErrorBlock v-else-if="error && !data" :error="error" @retry="reload" />
    <template v-else-if="data">
      <section class="sect"><h2 class="sect__title">{{ $t('srv.copyTitle') }}</h2><p class="sect__lead">{{ $t('srv.copyNote') }}</p>
        <div class="keep"><Ic class="keep__ic" :class="{ 'text-danger!': data.state === 'error', 'spin': data.state === 'running' }" :n="data.state === 'running' ? 'ph:circle-notch' : data.state === 'error' ? 'ph:warning-circle' : data.at ? 'ph:check-circle' : 'ph:floppy-disk'" /><div class="keep__main" role="status"><b>{{ data.state === 'running' ? $t('srv.copying') : data.at ? $t('srv.copyLast', { ago: fmt.ago(data.at) }) : $t('srv.copyNone') }}</b><span v-if="data.state === 'error'" class="text-danger wrap-anywhere">{{ $t('srv.copyFail', { why: data.error }) }}</span><span class="line__meta"><Dots :parts="[data.sizeBytes != null && fmt.size(data.sizeBytes), auto?.nextAt && $t('srv.copyNext', { date: fmt.date(auto.nextAt, { day: 'numeric', month: 'long' }), time: timeOf(auto.nextAt, fmt.locale.value) })]" /></span></div></div>
        <div class="form__actions"><button type="button" class="btn btn--ghost" :disabled="busy || data.state === 'running'" @click="make"><span>{{ $t('srv.copyNow') }}</span></button><a v-if="data.at" class="btn btn--text" href="/api/admin/backup/file" download><Ic n="ph:download-simple" /><span>{{ $t('srv.copyGet') }}</span></a></div>
        <p class="field__hint mt-4 max-w-[64ch]">{{ $t('srv.copyKey') }}</p>
        <details class="fold mt-2"><summary>{{ $t('srv.restore') }}<Ic n="ph:caret-down" /></summary><p class="field__hint mb-3 max-w-[64ch]">{{ $t('srv.restoreNote') }}</p><pre class="codeline" tabindex="0">{{ commands }}</pre><button type="button" class="btn btn--text -ml-3.5" @click="copy"><Ic n="ph:copy" /><span>{{ $t('srv.copy') }}</span></button></details></section>
      <section class="sect"><h2 class="sect__title">{{ $t('srv.carryTitle') }}</h2><p class="sect__lead">{{ $t('srv.carryNote') }}</p>
        <div class="form__actions"><a class="btn btn--ghost" href="/api/admin/settings/export" download><Ic n="ph:download-simple" /><span>{{ $t('srv.export') }}</span></a><button type="button" class="btn btn--text" :disabled="reading" @click="input!.click()"><Ic :n="reading ? 'ph:circle-notch' : 'ph:upload-simple'" :class="{ spin: reading }" /><span>{{ $t('srv.import') }}</span></button><input ref="input" type="file" accept="application/json,.json" class="hidden" tabindex="-1" :aria-label="$t('srv.import')" @change="choose"></div>
        <p v-if="problem" class="err mt-3" role="alert">{{ problem }}</p></section>
    </template>
    <Modal v-model:open="open" :title="$t(useful.length ? 'srv.importQ' : 'srv.importSame')">
      <p class="line__meta mb-3 wrap-anywhere">{{ fileName }}</p>
      <div v-if="useful.length" class="lines"><div v-for="(c, i) in useful" :key="i" class="line min-h-0!"><Ic class="line__ic" :n="ICON[c.action as 'add' | 'change']" /><span class="sr-only">{{ $t(`srv.will.${c.action}`) }}</span><span class="line__main"><span class="line__name whitespace-normal!">{{ c.kind === 'settings' ? field(c.name) : c.name }}</span><span class="line__meta wrap-anywhere"><Dots :parts="[kindName(c.kind), c.kind === 'settings' ? c.text?.replace(`${c.name}: `, '') : c.text]" /></span></span></div></div>
      <p v-if="same" class="field__hint mt-4">{{ $t('srv.importSkip', { n: same }) }}</p>
      <div class="form__actions mt-6"><button v-if="useful.length" type="button" class="btn btn--play" :disabled="busy" @click="apply">{{ $t('srv.importDo') }}</button><button type="button" class="btn btn--text" @click="open = false">{{ $t(useful.length ? 'act.cancel' : 'act.close') }}</button></div>
    </Modal>
  </div>
</template>

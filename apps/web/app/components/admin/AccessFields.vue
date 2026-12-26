<script setup lang="ts">
import type { Library, Limits, Role } from '~/api/types'
import { api } from '~/api/client'
// Что можно: одни и те же строки у человека, приглашения и набора
const props = defineProps<{ value: Access, apply: (patch: Partial<Access>) => Promise<unknown>, /** внутри формы */ quiet?: boolean }>()
const { t } = useI18n()
const { data: libraries, error, reload } = useLoad(() => api.get<Library[]>('/admin/libraries'))
const { busy, act } = useAct()
const isOn = (id: string) => !props.value.libraryIds || props.value.libraryIds.includes(id)
function toggle(id: string) {
  const all = libraries.value!.map(l => l.id)
  const next = isOn(id) ? (props.value.libraryIds ?? all).filter(x => x !== id) : [...props.value.libraryIds!, id]
  // Отмечены все — значит, и будущие тоже: ограничения нет
  act(() => props.apply({ libraryIds: all.every(x => next.includes(x)) ? null : next }))
}
const uid = useId()
const auth = useAuth()
const ways = computed(() => waysHere(auth.downloadsOn, auth.requestsOn))
const way = computed(() => wayHere(props.value, auth.downloadsOn, auth.requestsOn))
const role = (r: Role) => (v: unknown) => props.apply({ roles: withRole(props.value.roles, r, !!v) })
/** Без «оставлять на сервере» человек всё равно выбирает сам: права складываются */
const keeps = (v: unknown) => props.apply({ roles: withRole(withRole(props.value.roles, 'downloader', !!v), 'finder', true) })
const limit = (k: keyof Limits) => (v: unknown) => props.apply({ limits: { ...props.value.limits, [k]: v } })
const ages = computed(() => [{ value: '', label: t('access.anyAge') }, ...AGES.map(n => ({ value: String(n), label: t('access.upTo', { n }) }))])
const heights = computed(() => [{ value: '', label: t('ppl.anyHeight') }, ...[720, 1080, 2160].map(n => ({ value: String(n), label: heightName(n) }))])
const streams = computed(() => [{ value: '', label: t('cfg.noLimit') }, ...[1, 2, 3, 4, 5].map(n => ({ value: String(n), label: String(n) }))])
</script>

<template>
  <div class="access">
    <fieldset v-if="ways.length" class="radios" :disabled="busy"><legend class="access__title">{{ $t('way.title') }}</legend>
      <label v-for="w in ways" :key="w" class="radios__one"><input type="radio" :name="`way${uid}`" :value="w" :checked="way === w" @change="act(() => apply(withWay(value, w)))"><span class="set__main"><span class="set__name">{{ $t(`way.${w}`) }}</span><span class="set__note">{{ $t(`way.note.${w}`) }}</span></span></label>
    </fieldset>
    <template v-if="way === 'self'">
      <AutoRow :name="$t('ppl.canDownload')" :note="$t('ppl.canDownloadNote')" kind="switch" :value="value.roles.includes('downloader')" :save="keeps" :quiet="quiet" />
      <AutoRow v-if="value.roles.includes('downloader')" :name="$t('ppl.downloadsGb')" :note="$t('ppl.downloadsGbNote')" kind="number" :value="value.limits.downloadsGb" :min="1" :max="100000" :unit="$t('cfg.unit.gb')" :empty="$t('cfg.noLimit')" :save="limit('downloadsGb')" :quiet="quiet" />
    </template>
    <AutoRow v-if="way === 'ask' || way === 'auto'" :name="$t('ppl.requests')" kind="number" :value="value.limits.requestsPerWeek" :min="1" :max="1000" :empty="$t('cfg.noLimit')" :save="limit('requestsPerWeek')" :quiet="quiet" />
    <AutoRow v-if="auth.requestsOn" :name="$t('ppl.approves')" :note="$t('ppl.approvesNote')" kind="switch" :value="value.roles.includes('approver')" :save="role('approver')" :quiet="quiet" />
    <h3 class="access__title">{{ $t('way.sees') }}</h3>
    <div class="set items-start!"><span class="set__main"><span class="set__name">{{ $t('admin.libraries') }}</span><span class="set__note">{{ $t(!value.libraryIds ? 'access.allNote' : value.libraryIds.length ? 'access.someNote' : 'access.noneNote') }}</span><ErrorBlock v-if="error && !libraries" :error="error" @retry="reload" /></span>
      <span class="chips access__libs"><button v-for="l in libraries ?? []" :key="l.id" type="button" class="chip" :aria-pressed="isOn(l.id)" :disabled="busy" @click="toggle(l.id)"><Ic v-if="isOn(l.id)" n="ph:check" />{{ l.name }}</button></span></div>
    <AutoRow :name="$t('access.age')" :note="value.maxAge == null ? null : $t('access.ageNote')" kind="choice" :value="value.maxAge" :options="ages" :save="v => apply({ maxAge: v as number | null })" :quiet="quiet" />
    <h3 class="access__title">{{ $t('way.watches') }}</h3>
    <AutoRow :name="$t('ppl.streams')" kind="choice" :value="value.limits.streams" :options="streams" :save="limit('streams')" :quiet="quiet" />
    <AutoRow :name="$t('ppl.height')" kind="choice" :value="value.limits.height" :options="heights" :save="limit('height')" :quiet="quiet" />
    <AutoRow :name="$t('ppl.saveFiles')" :note="$t('ppl.saveFilesNote')" kind="switch" :value="value.limits.download" :save="limit('download')" :quiet="quiet" />
    <AutoRow v-if="auth.downloadsOn" :name="$t('ppl.ownAgent')" :note="$t('ppl.ownAgentNote')" kind="switch" :value="mayOwnAgent(value)" :save="v => apply({ limits: { ...value.limits, ownAgent: v === (way === 'self') ? null : !!v } })" :quiet="quiet" />
    <AutoRow :name="$t('ppl.ownPlugins')" :note="$t('ppl.ownPluginsNote')" kind="switch" :value="mayOwnPlugins(value)" :save="v => apply({ limits: { ...value.limits, ownPlugins: v === (value.maxAge == null) ? null : !!v } })" :quiet="quiet" />
    <AutoRow :name="$t('ppl.offline')" :note="$t('ppl.offlineNote')" kind="switch" :value="takesOffline(value)" :save="limit('offline')" :quiet="quiet" />
    <AutoRow :name="$t('ppl.transcode')" :note="$t('ppl.transcodeNote')" kind="switch" :value="value.limits.transcode" :save="limit('transcode')" :quiet="quiet" />
  </div>
</template>

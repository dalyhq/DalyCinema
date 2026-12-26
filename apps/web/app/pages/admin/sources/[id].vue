<script setup lang="ts">
import type { Indexer, IndexerFieldName, IndexerKind, IndexerPreview } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const route = useRoute()
const id = route.params.id === 'new' ? null : route.params.id as string
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const { busy, act } = useAct()

const form = ref(specToForm({ name: '', kind: 'html', url: '', config: null }))
/** Правила заменили целиком: поля перерисовываются с раскрытой обработкой */
const rev = ref(0)
const apiKey = ref('')
const cookie = ref('')
const dropCookie = ref(false)
const username = ref('')
const password = ref('')
const dropLogin = ref(false)
const priority = ref('25')
const { data: agent, old: agentless } = useHomeAgent()
const viaAgent = ref(false)
const { data: saved, error, reload } = useLoad(async () => {
  if (!id) return null
  const found = (await api.get<Indexer[]>('/admin/indexers')).find(i => i.id === id)
  if (!found) throw new ApiFailure(404, 'not_found', '')
  if (found.kind === 'plugin') { await navigateTo(`/admin/plugins/${found.pluginId}`, { replace: true }); return null }
  form.value = specToForm({ name: found.name, kind: found.kind, url: found.url, config: found.config })
  priority.value = String(found.priority ?? 25)
  viaAgent.value = !!found.viaAgent
  rev.value++
  return found
})
const spec = computed(() => formToSpec(form.value))
/** Вход описан, а входить нечем */
const noLogin = computed(() => !!spec.value.config?.auth && !(username.value.trim() && password.value) && (dropLogin.value || !saved.value?.hasLogin))
const ready = computed(() => specReady(spec.value) && !noLogin.value)
const why = computed(() => (pageMissing(spec.value) ? 'source.noPage' : authMissing(spec.value) ? 'source.auth.noFields' : specReady(spec.value) ? 'source.auth.noLogin' : 'source.notReady'))
const host = computed(() => { try { return new URL(spec.value.url).hostname.replace(/^www\./, '') } catch { return '' } })
const address = computed(() => { try { return [new URL(spec.value.url).hostname] } catch { return [] } })
const secrets = computed(() => ({ ...(apiKey.value && { apiKey: apiKey.value.trim() }), ...(dropCookie.value ? { cookie: '' } : cookie.value && { cookie: cookie.value.trim() }),
  // Входа больше нет — и хранить логин незачем
  ...(dropLogin.value || (saved.value?.hasLogin && !spec.value.config?.auth) ? { username: '', password: '' } : { ...(username.value.trim() && { username: username.value.trim() }), ...(password.value && { password: password.value }) }) }))

const HINTS: Record<IndexerKind, Partial<Record<IndexerFieldName | 'rows' | 'url', string>>> = {
  html: { url: 'https://example.org/search?q={q}', rows: 'table.results tr', title: 'a.title', link: 'a.magnet', details: 'a.title', size: 'td.size', seeders: 'td.seeds', leechers: 'td.leech', published: 'time' },
  json: { url: 'https://example.org/api?q={q}', rows: 'response.docs', title: 'title', link: 'magnet', details: 'page', size: 'size', seeders: 'stats.seeders', leechers: 'stats.leechers', published: 'date' },
  rss: { url: 'https://example.org/rss?q={q}', title: 'title', link: 'enclosure', details: 'link', size: 'size', seeders: 'seeders', leechers: 'leechers', published: 'pubDate' },
  torznab: { url: 'https://example.org/api' },
}
/** Нужны редко — в раскрывающемся разделе */
const RARE: IndexerFieldName[] = ['leechers', 'published']
const save = async () => {
  if (await act(async () => {
    const body = { ...spec.value, ...(!agentless.value && { viaAgent: viaAgent.value }), name: spec.value.name || host.value, ...secrets.value, priority: clamp(Number(priority.value) || 25, 1, 50) }
    await (id ? api.patch(`/admin/indexers/${id}`, body) : api.post('/admin/indexers', { ...body, enabled: true }))
  }, t('admin.saved'))) await navigateTo('/admin/sources')
}

// ─── Проверка правил на месте ───
const q = useLocalStorage('dc_source_q', '')
const looking = ref(false)
const seen = shallowRef<IndexerPreview | null>(null)
async function look() {
  looking.value = true
  const { kind, url, config } = spec.value
  try { seen.value = await api.post<IndexerPreview>('/admin/indexers/preview', { id: id ?? undefined, kind, url, config, viaAgent: viaAgent.value, ...secrets.value, q: q.value.trim() }) }
  catch (e) { seen.value = { ok: false, error: fmt.error(e), rows: 0, items: [] } }
  looking.value = false
}
const linkKind = (i: IndexerPreview['items'][number]) => t(i.link ? (i.link.startsWith('magnet:') ? 'source.magnet' : 'source.torrent') : i.details ? 'source.onPage' : 'source.noLink')

// ─── Описание текстом: перенести источник на другой сервер или поделиться им ───
const textOpen = ref(false)
const text = ref('')
const textBad = ref(false)
const area = useTemplateRef<HTMLTextAreaElement>('area')
function showText() { text.value = JSON.stringify(spec.value, null, 2); textBad.value = false; textOpen.value = true }
async function copy() {
  // По адресу домашней сети без https буфер обмена браузеру недоступен: остаётся выделить
  try { await navigator.clipboard.writeText(text.value); ui.toast(t('source.copied')); textOpen.value = false }
  catch { area.value?.select() }
}
function apply() {
  const s = parseSpec(text.value)
  textBad.value = !s
  if (!s) return
  form.value = specToForm(s)
  rev.value++
  textOpen.value = false
}
</script>

<template>
  <div>
    <div class="page__head"><NuxtLink class="icon-btn -ml-3" to="/admin/sources" :aria-label="$t('act.back')"><Ic n="ph:arrow-left" /></NuxtLink><h1 class="page__title">{{ $t(id ? 'admin.sourceEdit' : 'source.new') }}</h1><div class="page__end"><button type="button" class="btn btn--text" @click="showText"><Ic n="ph:brackets-curly" />{{ $t('source.text') }}</button></div></div>
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <NeedsLogin v-if="saved?.needsLogin" :note="saved.lastError" />
    <div v-if="!error && (!id || saved)" class="src">
      <form id="source-form" class="form content-start" @submit.prevent="save">
        <div class="field"><span class="field__label">{{ $t('source.kind') }}</span><div class="chips"><button v-for="k in KINDS" :key="k" type="button" class="chip" :aria-pressed="form.kind === k" @click="form.kind = k"><Ic :n="signOf(k)" />{{ $t(`source.kinds.${k}`) }}</button></div><span class="field__hint">{{ $t(`source.kindNote.${form.kind}`) }}<template v-if="!id"> {{ $t('source.needCode') }} <NuxtLink class="link" to="/admin/plugins">{{ $t('source.toPlugins') }}</NuxtLink></template></span></div>
        <label class="field"><span class="field__label">{{ $t('source.url') }}</span><input v-model="form.url" class="input font-mono" inputmode="url" autocapitalize="off" spellcheck="false" :placeholder="HINTS[form.kind].url" required><span v-if="form.kind !== 'torznab'" class="field__hint">{{ $t('source.urlNote') }}</span></label>
        <label class="field"><span class="field__label">{{ $t('admin.libName') }}</span><input v-model="form.name" class="input" :placeholder="host"></label>
        <label v-if="form.kind === 'torznab'" class="field"><span class="field__label">{{ $t('admin.sourceKey') }}</span><input v-model="apiKey" class="input" type="password" autocomplete="off" :placeholder="saved?.hasKey ? $t('admin.keyKept') : ''"></label>
        <template v-else>
          <component :is="form.kind === 'rss' ? 'details' : 'div'" class="fold">
            <summary v-if="form.kind === 'rss'">{{ $t('source.rules') }}<Ic n="ph:caret-down" /></summary>
            <p v-else class="field__label">{{ $t('source.rules') }}</p>
            <p class="field__hint mt-1 mb-3">{{ $t(`source.rulesNote.${form.kind}`) }}</p>
            <div :key="rev" class="rules">
              <label v-if="form.kind !== 'rss'" class="rule"><span class="rule__label">{{ $t('source.rows') }}</span><input v-model="form.rows" class="input input--sm font-mono" :placeholder="HINTS[form.kind].rows" spellcheck="false" autocapitalize="off"></label>
              <template v-for="f in FIELDS.filter(x => !RARE.includes(x))" :key="f">
                <FieldRule v-model="form.fields[f]" :kind="form.kind" :label="$t(`source.field.${f}`)" :placeholder="HINTS[form.kind][f]" :required="f === 'title' && form.kind !== 'rss'" />
                <FieldRule v-if="f === 'details' && (Object.values(form.fields.details).some(Boolean) || form.pageLink.select)" v-model="form.pageLink" kind="html" :label="$t('source.pageLink')" placeholder="a.magnet" />
              </template>
            </div>
          </component>
          <details v-if="form.kind !== 'rss'" class="fold">
            <summary>{{ $t('source.auth.title') }}<span v-if="saved?.hasLogin && !dropLogin" class="font-normal text-fg-3">{{ $t('source.auth.kept') }}</span><Ic n="ph:caret-down" /></summary>
            <div class="form mt-3">
              <p class="field__hint -mb-2">{{ $t('source.auth.note') }}</p>
              <label class="field"><span class="field__label">{{ $t('source.auth.url') }}</span><input v-model="form.auth.url" class="input input--sm font-mono" inputmode="url" autocapitalize="off" spellcheck="false" placeholder="https://example.org/login"></label>
              <div class="form__row"><label class="field"><span class="field__label">{{ $t('source.auth.username') }}</span><input v-model="username" class="input input--sm" autocomplete="off" autocapitalize="off" spellcheck="false" :disabled="dropLogin" :placeholder="saved?.hasLogin && !dropLogin ? $t('source.auth.kept') : ''"></label><label class="field"><span class="field__label">{{ $t('source.auth.password') }}</span><input v-model="password" class="input input--sm" type="password" autocomplete="new-password" :disabled="dropLogin" :placeholder="saved?.hasLogin && !dropLogin ? $t('source.auth.keptPass') : ''"></label></div>
              <button v-if="saved?.hasLogin" type="button" class="btn btn--text -mt-3 -ml-2.5 justify-self-start" @click="dropLogin = !dropLogin; username = password = ''">{{ $t(dropLogin ? 'act.undo' : 'source.auth.drop') }}</button>
              <div class="field"><div class="form__row"><label class="field"><span class="field__label">{{ $t('source.auth.user') }}</span><input v-model="form.auth.user" class="input input--sm font-mono" placeholder="username" autocapitalize="off" spellcheck="false"></label><label class="field"><span class="field__label">{{ $t('source.auth.pass') }}</span><input v-model="form.auth.pass" class="input input--sm font-mono" placeholder="password" autocapitalize="off" spellcheck="false"></label></div><span class="field__hint">{{ $t('source.auth.fieldsNote') }}</span></div>
              <label class="field"><span class="field__label">{{ $t('source.auth.extra') }}</span><textarea v-model="form.auth.extra" class="input font-mono min-h-20!" placeholder="remember: 1" autocapitalize="off" spellcheck="false" /><span class="field__hint">{{ $t('source.auth.extraNote') }}</span></label>
              <label class="field"><span class="field__label">{{ $t('source.auth.check') }}</span><input v-model="form.auth.check" class="input input--sm font-mono" placeholder="a.logout" autocapitalize="off" spellcheck="false"><span class="field__hint">{{ $t('source.auth.checkNote') }}</span></label>
            </div>
          </details>
          <details class="fold" :class="{ '-mt-3': form.kind !== 'rss' }">
            <summary>{{ $t('source.extra') }}<Ic n="ph:caret-down" /></summary>
            <div class="form mt-3">
              <div :key="rev" class="rules"><FieldRule v-for="f in RARE" :key="f" v-model="form.fields[f]" :kind="form.kind" :label="$t(`source.field.${f}`)" :placeholder="HINTS[form.kind][f]" /></div>
              <div class="field"><span class="field__label">Cookie</span><CookieInput v-model="cookie" label="Cookie" :hosts="address" :kept="saved?.hasCookie" :disabled="dropCookie" /><span class="field__hint">{{ $t('source.cookieNote') }} <button v-if="saved?.hasCookie" type="button" class="link" @click.prevent="dropCookie = !dropCookie; cookie = ''">{{ $t(dropCookie ? 'act.undo' : 'source.cookieDrop') }}</button></span></div>
              <label class="field"><span class="field__label">{{ $t('source.headers') }}</span><textarea v-model="form.headers" class="input font-mono min-h-20!" placeholder="Referer: https://example.org/" spellcheck="false" autocapitalize="off" /></label>
              <div class="field"><span class="field__label">{{ $t('source.categories') }}</span><div class="form__row"><input v-for="k in (['movie', 'series', 'anime'] as const)" :key="k" v-model="form.categories[k]" class="input input--sm font-mono" :placeholder="$t(`kind.${k}`)" :aria-label="$t(`kind.${k}`)" spellcheck="false" autocapitalize="off"></div><span class="field__hint">{{ $t('source.categoriesNote') }}</span></div>
            </div>
          </details>
        </template>
        <ViaAgent v-if="!agentless" quiet :value="viaAgent" :agent="agent" :save="async (v) => { viaAgent = !!v }" />
        <details class="fold -mt-3">
          <summary>{{ $t('source.fine') }}<Ic n="ph:caret-down" /></summary>
          <div class="form mt-3">
            <label class="field"><span class="field__label">{{ $t('source.priority') }}</span><input v-model="priority" class="input input--sm w-24!" inputmode="numeric" maxlength="2"><span class="field__hint">{{ $t('source.priorityNote') }}</span></label>
            <template v-if="form.kind !== 'torznab'">
              <div class="field"><span class="field__label">{{ $t('source.method') }}</span><div class="chips"><button v-for="m in (['get', 'post'] as const)" :key="m" type="button" class="chip" :aria-pressed="form.method === m" @click="form.method = m">{{ m.toUpperCase() }}</button></div></div>
              <label v-if="form.method === 'post'" class="field"><span class="field__label">{{ $t('source.body') }}</span><textarea v-model="form.body" class="input font-mono min-h-20!" placeholder="search={q}&page={page}" spellcheck="false" autocapitalize="off" /><span class="field__hint">{{ $t('source.bodyNote') }}</span></label>
              <div class="field"><span class="field__label">{{ $t('source.pages') }}</span><div class="form__row form__row--3"><label v-for="k in (['max', 'start', 'step'] as const)" :key="k" class="field"><input v-model="form.pages[k]" class="input input--sm" inputmode="numeric" placeholder="1"><span class="field__hint">{{ $t(`source.page.${k}`) }}</span></label></div><span class="field__hint" :class="{ 'text-danger!': pageMissing(spec) }">{{ $t('source.pagesNote') }}</span></div>
              <div class="form__row"><label class="field"><span class="field__label">{{ $t('source.delay') }}</span><input v-model="form.delay" class="input input--sm" inputmode="numeric" placeholder="1000"></label><label class="field"><span class="field__label">{{ $t('source.charset') }}</span><input v-model="form.charset" class="input input--sm font-mono" placeholder="utf-8" spellcheck="false" autocapitalize="off"></label></div>
              <label v-if="form.kind === 'html'" class="field"><span class="field__label">{{ $t('source.login') }}</span><input v-model="form.login" class="input input--sm font-mono" placeholder="form.login" spellcheck="false" autocapitalize="off"><span class="field__hint">{{ $t('source.loginNote') }}</span></label>
              <div class="field"><span class="field__label">{{ $t('source.filter') }}</span>
                <div v-for="(f, i) in form.filter" :key="i" class="cond"><input v-model="f.select" class="input input--sm font-mono" :aria-label="$t('source.filterWhere')" :placeholder="$t('source.filterWhere')" spellcheck="false" autocapitalize="off"><input v-if="form.kind !== 'json'" v-model="f.attr" class="input input--sm font-mono" :aria-label="$t('source.attr')" :placeholder="$t('source.attr')" spellcheck="false" autocapitalize="off"><input v-model="f.regex" class="input input--sm font-mono" aria-label="Regex" placeholder="Regex" spellcheck="false" autocapitalize="off"><button type="button" class="chip" :aria-pressed="f.not" @click="f.not = !f.not">{{ $t('source.filterNot') }}</button><button type="button" class="icon-btn icon-btn--sm" :aria-label="$t('act.delete')" @click="form.filter.splice(i, 1)"><Ic n="ph:x" /></button></div>
                <button type="button" class="btn btn--text -ml-2.5 justify-self-start" @click="form.filter.push(emptyFilter())"><Ic n="ph:plus" />{{ $t('source.filterAdd') }}</button><span class="field__hint">{{ $t('source.filterNote') }}</span></div>
            </template>
          </div>
        </details>
      </form>

      <section class="src__see" :aria-label="$t('admin.test')">
        <form class="flex gap-2" @submit.prevent="look"><input v-model="q" class="input input--sm min-w-0 flex-1" type="search" :placeholder="$t('source.tryQuery')" :aria-label="$t('source.tryQuery')"><button class="btn btn--ghost h-10! flex-none" :disabled="looking || !form.url"><Ic :n="looking ? 'ph:circle-notch' : 'ph:pulse'" :class="{ spin: looking }" /><span>{{ $t('admin.test') }}</span></button></form>
        <p v-if="!seen" class="field__hint mt-3">{{ $t('source.tryNote') }}</p>
        <template v-else>
          <p class="mt-4 text-sm" :class="seen.ok ? 'text-fg-2' : 'text-danger'" role="status">{{ seen.ok ? $t('source.found', { rows: seen.rows, items: seen.items.length }) : seen.error || $t('err.common') }}<span v-if="seen.status" class="text-fg-3"> · HTTP {{ seen.status }}</span></p>
          <div v-if="seen.items.length" class="lines src__items mt-3"><div v-for="(i, n) in seen.items" :key="n" class="line min-h-0!"><span class="line__main"><span class="line__name whitespace-normal!">{{ i.title }}</span><span class="line__meta"><Dots :parts="[i.sizeBytes ? fmt.size(i.sizeBytes) : $t('source.noSize'), i.seeders != null && $t('n.seeders', i.seeders), fmt.ago(i.publishedAt)]" /><span class="sep"> · </span><span :class="{ 'text-danger': !i.link && !i.details }">{{ linkKind(i) }}</span></span></span></div></div>
          <details v-if="seen.sample" :key="String(seen.items.length > 0)" class="fold mt-4" :open="!seen.items.length"><summary>{{ $t('source.answer') }}<Ic n="ph:caret-down" /></summary><pre class="src__raw">{{ seen.sample }}</pre></details>
        </template>
      </section>
      <div class="form__actions src__save"><button form="source-form" class="btn btn--play" :disabled="busy || !ready">{{ $t('act.save') }}</button><span v-if="!ready && form.url" class="field__hint">{{ $t(why) }}</span></div>
    </div>

    <Modal v-model:open="textOpen" wide :title="$t('source.text')">
      <div class="form">
        <p class="field__hint">{{ $t('source.textNote') }}</p>
        <textarea ref="area" v-model="text" class="input font-mono min-h-72! text-[13px]!" spellcheck="false" autocapitalize="off" :aria-label="$t('source.text')" :aria-invalid="textBad" @input="textBad = false" />
        <p v-if="textBad" class="err" role="alert">{{ $t('source.textBad') }}</p>
        <div class="form__actions"><button type="button" class="btn btn--play" @click="apply">{{ $t('act.apply') }}</button><button type="button" class="btn btn--ghost" @click="copy"><Ic n="ph:copy" /><span>{{ $t('source.copy') }}</span></button></div>
      </div>
    </Modal>
  </div>
</template>

<script setup lang="ts">
import type { AuditRow, Feed, People, PersonRow } from '~/api/types'
import { api } from '~/api/client'
const fmt = useFmt()
const { field, value } = useFieldName()
const KINDS = { person: 'ph:user', invite: 'ph:ticket', preset: 'ph:users', library: 'ph:folders', title: 'ph:film-slate', file: 'ph:file-video', source: 'ph:plugs-connected', profile: 'ph:sliders-horizontal', plugin: 'ph:puzzle-piece', settings: 'ph:gear', key: 'ph:key', backup: 'ph:floppy-disk', schedule: 'ph:clock', playing: 'ph:play-circle', webhook: 'ph:broadcast' } as const
type Kind = keyof typeof KINDS
const icon = (r: AuditRow) => KINDS[r.kind.split('.')[0] as Kind] ?? 'ph:pencil-simple'
const user = ref('')
const kind = ref<'' | Kind>('')
const ask = computed(() => ({ user: user.value, kind: kind.value }))
const { data, error, pending, reload } = useLoad(s => api.get<Feed<AuditRow>>('/admin/audit', ask.value, s), [ask])
const { old } = useOldServer(error)
const { data: people } = useLoad(async (): Promise<PersonRow[]> => toPeople(await api.get<People>('/admin/users')).items)
const items = shallowRef<AuditRow[]>([])
const next = ref<string | null>(null)
watch(data, (d) => { items.value = d?.items ?? []; next.value = d?.next ?? null })
const { busy, act } = useAct()
const older = () => act(async () => { const d = await api.get<Feed<AuditRow>>('/admin/audit', { ...ask.value, before: next.value }); items.value = [...items.value, ...d.items]; next.value = d.next })
const day = (iso: string) => fmt.date(iso, { day: 'numeric', month: 'long', ...(new Date(iso).getFullYear() !== new Date().getFullYear() && { year: 'numeric' }) })
const days = computed(() => { const out: { name: string, rows: AuditRow[] }[] = []; for (const r of items.value) { const name = day(r.at); if (out.at(-1)?.name === name) out.at(-1)!.rows.push(r); else out.push({ name, rows: [r] }) } return out })
const filtered = computed(() => !!user.value || !!kind.value)
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.audit') }}</h1></div>
    <p class="sect__lead">{{ $t('srv.auditNote') }}</p>
    <StateBlock v-if="old" icon="ph:list-magnifying-glass" :title="$t('ovw.old')" :text="$t('ovw.oldText')" />
    <template v-else>
      <div class="mb-6 flex flex-wrap gap-2"><Pick v-model="user" :label="$t('srv.who')" :options="[{ value: '', label: $t('srv.anyone') }, ...(people ?? []).map(p => ({ value: p.id, label: p.name }))]" neutral="" /><Pick v-model="kind" :label="$t('srv.what')" :options="[{ value: '' as const, label: $t('srv.anything') }, ...(Object.keys(KINDS) as Kind[]).map(k => ({ value: k, label: $t(`srv.kind.${k}`) }))]" neutral="" /></div>
      <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
      <StateBlock v-else-if="data && !items.length && !pending" icon="ph:list-magnifying-glass" :title="$t(filtered ? 'filter.nothing' : 'srv.noAudit')" :text="filtered ? undefined : $t('srv.noAuditText')"><button v-if="filtered" type="button" class="btn btn--ghost" @click="user = ''; kind = ''">{{ $t('filter.reset') }}</button></StateBlock>
      <section v-for="d in days" :key="d.name" class="acts"><h2 class="acts__day">{{ d.name }}</h2>
        <div class="lines"><div v-for="r in d.rows" :key="r.id" class="line items-start!"><Ic class="line__ic mt-0.5" :n="icon(r)" /><span class="line__main"><span class="line__name whitespace-normal! wrap-anywhere">{{ r.text }}</span>
          <ul v-if="r.changes.length" class="acts__list"><li v-for="(c, i) in r.changes.slice(0, 8)" :key="i"><span>{{ field(c.field) }}</span><template v-if="c.from != null"><s>{{ value(c.from, c.field) }}</s><Ic n="ph:arrow-right" /><span class="sr-only">{{ $t('srv.became') }}</span></template><b>{{ value(c.to, c.field) }}</b></li><li v-if="r.changes.length > 8">{{ $t('srv.moreChanges', { n: r.changes.length - 8 }) }}</li></ul>
          <span class="line__meta">{{ r.by?.name ?? $t('srv.self') }}</span></span><time class="line__meta flex-none" :datetime="r.at">{{ timeOf(r.at, fmt.locale.value) }}</time></div></div></section>
      <button v-if="next" type="button" class="btn btn--ghost mt-5" :disabled="busy" @click="older">{{ $t('srv.older') }}</button>
    </template>
  </div>
</template>

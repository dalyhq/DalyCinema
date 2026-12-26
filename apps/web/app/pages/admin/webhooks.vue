<script setup lang="ts">
import type { NoticeKind, Webhook } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const ui = useUi()
const { data, error, reload } = useLoad(() => api.get<Webhook[]>('/admin/webhooks'))
const { busy, act } = useAct()
const auth = useAuth()
const KINDS: NoticeKind[] = ['episode', 'available', ...(auth.requestsOn ? ['request', 'approved', 'declined'] as const : []), 'problem']
const ICONS = { json: 'ph:brackets-curly', discord: 'ph:chats', telegram: 'ph:paper-plane-tilt' } as const
const NAMES = { json: 'JSON', discord: 'Discord', telegram: 'Telegram' }
const HINTS = { json: 'https://example.org/hook', discord: 'https://discord.com/api/webhooks/…', telegram: 'https://api.telegram.org/bot…' }

const form = ref<{ id?: string, name: string, format: Webhook['format'], url: string, chatId: string, events: NoticeKind[] } | null>(null)
const open = computed({ get: () => !!form.value, set: (o) => { if (!o) form.value = null } })
const edit = (h?: Webhook) => { form.value = h ? { id: h.id, name: h.name, format: h.format, url: '', chatId: h.chatId ?? '', events: [...h.events] } : { name: '', format: 'json', url: '', chatId: '', events: ['episode', 'available', 'problem'] } }
const toggleKind = (k: NoticeKind) => { const f = form.value!; f.events = f.events.includes(k) ? f.events.filter(x => x !== k) : [...f.events, k] }
const ready = computed(() => { const f = form.value; return !!f && !!f.name.trim() && !!f.events.length && (!!f.id || !!f.url.trim()) && (f.format !== 'telegram' || !!f.chatId.trim()) })
const save = () => act(async () => {
  const { id, name, format, url, chatId, events } = form.value!
  const body = { name: name.trim(), format, events, ...(url.trim() && { url: url.trim() }), ...(format === 'telegram' && { chatId: chatId.trim() }) }
  await (id ? api.patch(`/admin/webhooks/${id}`, body) : api.post('/admin/webhooks', { ...body, enabled: true }))
  form.value = null
  await reload()
})

const testing = ref('')
async function test(h: Webhook) {
  testing.value = h.id
  await act(async () => {
    const r = await api.post<{ ok: boolean, error?: string } | undefined>(`/admin/webhooks/${h.id}/test`)
    ui.toast(r?.ok === false ? r.error || t('err.common') : t('hook.sent', { name: h.name }))
    await reload()
  })
  testing.value = ''
}
const removing = shallowRef<Webhook | null>(null)
const asking = computed({ get: () => !!removing.value, set: (o) => { if (!o) removing.value = null } })
const remove = () => act(async () => { await api.del(`/admin/webhooks/${removing.value!.id}`); removing.value = null; await reload() })
const menu = (h: Webhook, el: Element) => ui.openMenu(h.name, [
  { icon: 'ph:paper-plane-tilt', label: t('hook.test'), act: () => test(h) },
  { icon: 'ph:pencil-simple', label: t('act.edit'), act: () => edit(h) },
  { icon: 'ph:trash', label: t('act.delete'), danger: true, act: () => { removing.value = h } },
], el)
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('admin.webhooks') }}</h1><div v-if="data?.length" class="page__end"><button type="button" class="btn btn--ghost btn--sm" @click="edit()"><Ic n="ph:plus" /><span>{{ $t('act.add') }}</span></button></div></div>
    <p v-if="data?.length" class="sect__lead">{{ $t('hook.lead') }}</p>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <StateBlock v-else-if="data && !data.length" icon="ph:broadcast" :title="$t('hook.none')" :text="$t('hook.noneText')"><button type="button" class="btn btn--play" @click="edit()"><Ic n="ph:plus" /><span>{{ $t('act.add') }}</span></button></StateBlock>
    <div v-else class="lines"><div v-for="h in data ?? []" :key="h.id" class="line"><Ic class="line__ic" :n="ICONS[h.format]" /><button type="button" class="line__main line--btn" @click="edit(h)"><span class="line__name">{{ h.name }}</span><span class="line__meta truncate">{{ NAMES[h.format] }} · {{ h.url }}</span><span class="line__meta">{{ h.events.length === KINDS.length ? $t('hook.all') : h.events.map(k => $t(`hook.kind.${k}`)).join(', ') }}</span><span v-if="testing === h.id" class="line__meta">{{ $t('admin.testing') }}</span><span v-else-if="h.lastError" class="line__meta text-danger!">{{ h.lastError }}</span></button><Toggle :model-value="h.enabled" :label="h.name" @update:model-value="v => act(async () => { await api.patch(`/admin/webhooks/${h.id}`, { enabled: v }); await reload() })" /><button type="button" class="icon-btn" :aria-label="$t('act.moreTitle', { title: h.name })" @click="menu(h, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></div></div>

    <Modal v-model:open="open" :title="$t(form?.id ? 'hook.edit' : 'hook.new')">
      <form v-if="form" class="form" @submit.prevent="save">
        <div class="form__row"><label class="field"><span class="field__label">{{ $t('admin.libName') }}</span><input v-model="form.name" class="input" maxlength="100"></label>
          <div class="field"><span class="field__label">{{ $t('hook.format') }}</span><Pick v-model="form.format" wide :label="$t('hook.format')" :options="(['json', 'discord', 'telegram'] as const).map(x => ({ value: x, label: NAMES[x] }))" /></div></div>
        <label class="field"><span class="field__label">{{ $t('hook.url') }}</span><input v-model="form.url" class="input" type="url" autocomplete="off" spellcheck="false" :placeholder="form.id ? $t('admin.keyKept') : HINTS[form.format]"><span class="field__hint">{{ $t('hook.urlNote') }}</span></label>
        <label v-if="form.format === 'telegram'" class="field"><span class="field__label">{{ $t('hook.chat') }}</span><input v-model="form.chatId" class="input" autocomplete="off"></label>
        <div class="field"><span class="field__label">{{ $t('hook.events') }}</span><div class="chips"><button v-for="k in KINDS" :key="k" type="button" class="chip" :aria-pressed="form.events.includes(k)" @click="toggleKind(k)">{{ $t(`hook.kind.${k}`) }}</button></div></div>
        <div class="form__actions"><button class="btn btn--play" :disabled="busy || !ready">{{ $t('act.save') }}</button></div>
      </form>
    </Modal>
    <Confirm v-model:open="asking" :title="$t('hook.removeQ', { name: removing?.name })" :action="$t('act.delete')" :busy="busy" @confirm="remove" />
  </div>
</template>

<script setup lang="ts">
import type { ApiKey, ApiScope } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const { data, error, reload } = useLoad(() => api.get<ApiKey[]>('/admin/keys'))
const { old } = useOldServer(error)
const { busy, act } = useAct()
const SCOPES: ApiScope[] = ['read', 'library', 'admin']
/** Каждая следующая область включает предыдущие: называем самую широкую */
const scope = (k: ApiKey) => [...SCOPES].reverse().find(s => k.scopes.includes(s)) ?? 'read'

const open = ref(false)
const form = reactive({ name: '', scope: 'read' as ApiScope })
const problem = ref('')
/** Ключ показываем один раз: сервер хранит только отпечаток */
const made = shallowRef<ApiKey | null>(null)
function add() { made.value = null; problem.value = ''; Object.assign(form, { name: '', scope: 'read' }); open.value = true }
watch(open, (o) => { if (!o) made.value = null })
const create = () => act(async () => {
  problem.value = ''
  try { made.value = await api.post<ApiKey>('/admin/keys', { name: form.name.trim(), scopes: [form.scope] }) }
  catch (e) { if (e instanceof ApiFailure && e.field) problem.value = fmt.error(e); throw e }
  await reload()
})
const copy = async () => { try { await navigator.clipboard.writeText(made.value!.key!); ui.toast(t('srv.keyCopied')) } catch { ui.toast(t('srv.copyFailed')) } }
const removing = shallowRef<ApiKey | null>(null)
const asking = computed({ get: () => !!removing.value, set: (o) => { if (!o) removing.value = null } })
const remove = () => act(async () => { await api.del(`/admin/keys/${removing.value!.id}`); removing.value = null; await reload() })
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.keys') }}</h1><div v-if="data?.length" class="page__end"><button type="button" class="btn btn--ghost btn--sm" @click="add"><Ic n="ph:plus" /><span>{{ $t('srv.keyNew') }}</span></button></div></div>
    <StateBlock v-if="old" icon="ph:key" :title="$t('ovw.old')" :text="$t('ovw.oldText')" />
    <ErrorBlock v-else-if="error && !data" :error="error" @retry="reload" />
    <StateBlock v-else-if="data && !data.length" icon="ph:key" :title="$t('srv.noKeys')" :text="$t('srv.keysNote')"><button type="button" class="btn btn--play" @click="add">{{ $t('srv.keyNew') }}</button></StateBlock>
    <template v-else><p class="sect__lead">{{ $t('srv.keysNote') }}</p>
      <div class="lines"><div v-for="k in data ?? []" :key="k.id" class="line"><Ic class="line__ic" n="ph:key" /><span class="line__main"><span class="line__name">{{ k.name }}</span><span class="line__meta text-fg-2!">{{ $t(`srv.scope.${scope(k)}`) }}</span><span class="line__meta"><Dots :parts="[$t('srv.made', { date: fmt.date(k.createdAt, { day: 'numeric', month: 'long', year: 'numeric' }) }), k.lastUsedAt ? $t('srv.used', { ago: fmt.ago(k.lastUsedAt) }) : $t('srv.unused')]" /></span></span><button type="button" class="btn btn--text" :aria-label="`${$t('srv.revoke')}: ${k.name}`" @click="removing = k">{{ $t('srv.revoke') }}</button></div></div></template>

    <Modal v-model:open="open" :title="$t(made ? 'srv.keyReady' : 'srv.keyNew')">
      <div v-if="made" class="form"><p class="state__text">{{ $t('srv.keyOnce') }}</p><input class="input font-mono text-[14px]!" readonly :value="made.key" :aria-label="$t('srv.key')" @focus="($event.target as HTMLInputElement).select()"><div class="form__actions"><button type="button" class="btn btn--play" @click="copy"><Ic n="ph:copy" /><span>{{ $t('inv.copy') }}</span></button><button type="button" class="btn btn--text" @click="open = false">{{ $t('srv.saved') }}</button></div><p class="field__hint">{{ $t('srv.keyHow') }}</p><pre class="codeline" tabindex="0">Authorization: Bearer {{ $t('srv.key').toLocaleLowerCase() }}</pre></div>
      <form v-else class="form" @submit.prevent="create">
        <label class="field"><span class="field__label">{{ $t('admin.libName') }}</span><input v-model="form.name" class="input" maxlength="60" required :placeholder="$t('srv.keyHint')" :aria-invalid="!!problem"><span v-if="problem" class="err text-[13px]!" role="alert">{{ problem }}</span></label>
        <fieldset class="radios"><legend class="field__label">{{ $t('srv.scopeName') }}</legend><label v-for="s in SCOPES" :key="s" class="radios__one"><input v-model="form.scope" type="radio" name="scope" :value="s"><span class="set__main"><span class="set__name">{{ $t(`srv.scope.${s}`) }}</span><span class="set__note">{{ $t(`srv.scopeNote.${s}`) }}</span></span></label></fieldset>
        <div class="form__actions"><button class="btn btn--play" :disabled="busy || !form.name.trim()">{{ $t('srv.keyMake') }}</button></div>
      </form>
    </Modal>
    <Confirm v-model:open="asking" :title="$t('srv.revokeQ', { name: removing?.name })" :text="$t('srv.revokeText')" :action="$t('srv.revoke')" :busy="busy" @confirm="remove" />
  </div>
</template>

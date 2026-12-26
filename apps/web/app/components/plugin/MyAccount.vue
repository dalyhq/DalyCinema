<script setup lang="ts">
import type { MyPlugin } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const props = defineProps<{ p: MyPlugin, /** открыть сразу */ start?: boolean }>()
const emit = defineEmits<{ saved: [p: MyPlugin | null] }>()
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const { busy, act } = useAct()
const base = computed(() => `/me/plugins/${props.p.id}`)
const mood = computed(() => accountMood(props.p))
const open = ref(!!props.start)
/** Вход прежних плагинов — обычные поля: своего окна у него нет, а отключить его тоже нужно */
const plain = computed(() => !props.p.signIn && props.p.account.state !== 'none')

// Личные поля обязательны для самого человека
const fields = computed(() => props.p.settings.map(s => ({ ...s, personal: false })))
const form = ref(pluginForm(fields.value, props.p.values))
const dropped = ref<string[]>([])
const said = ref<Record<string, string>>({})
watch(form, () => { said.value = {} }, { deep: true })
const shown = computed(() => pluginShown(fields.value, form.value))
const changes = computed(() => pluginChanges(fields.value, props.p.values, form.value, dropped.value))
const issues = computed(() => pluginIssues(fields.value, form.value, props.p.hasSecrets, dropped.value))
const dirty = computed(() => Object.keys(changes.value).length > 0)
async function save() {
  busy.value = true
  try {
    emit('saved', await api.patch<MyPlugin>(base.value, { values: changes.value }))
    ui.toast(t('admin.saved'))
    await nextTick()
    form.value = pluginForm(fields.value, props.p.values)
    dropped.value = []
  }
  catch (e) { if (e instanceof ApiFailure && e.field && shown.value.some(s => s.key === e.field)) said.value = { [e.field]: fmt.error(e) }; else ui.toast(fmt.error(e)) }
  finally { busy.value = false }
}
const checked = ref<string | null>(null)
const check = () => act(async () => {
  const r = await api.post<{ ok: boolean, error?: string | null }>(`${base.value}/test`)
  checked.value = r.ok ? null : r.error || t('err.common')
  if (r.ok) ui.toast(t(mood.value === 'works' ? 'acct.mood.works' : 'acct.works'))
  emit('saved', null)
})
const set = (body: Partial<Pick<MyPlugin, 'enabled' | 'viaAgent'>>) => act(async () => emit('saved', await api.patch<MyPlugin>(base.value, body)))
const updating = ref(false)
const asking = ref(false)
const drop = () => act(async () => {
  if (props.p.own) await api.del(base.value)
  else await api.del(`${base.value}/account`)
  asking.value = false
  emit('saved', null)
}, t(props.p.own ? 'myPlugin.gone' : 'acct.gone'))
watch(() => props.p, (p) => { if (!dirty.value) form.value = pluginForm(fields.value, p.values) })
const viaMine = (ownAgent: boolean) => act(async () => emit('saved', await api.patch<MyPlugin>(base.value, { ownAgent })))
</script>

<template>
  <div :id="`plugin-${p.id}`" class="myacct">
    <button type="button" class="line line--btn" :aria-expanded="open" @click="open = !open"><PluginIcon :icon="p.icon" :ability="mainAbility(p.provides)" :size="32" /><span class="line__main"><span class="line__name">{{ p.name }}</span><span class="line__meta flex! items-center gap-1.5"><Ic :n="ACCOUNT_ICONS[mood]" :class="{ 'text-danger!': mood === 'login' }" />{{ $t(`acct.mood.${mood}`) }}</span></span><Ic :n="open ? 'ph:caret-up' : 'ph:caret-down'" class="text-fg-4" /></button>
    <div v-if="open" class="myacct__in">
      <p v-if="p.own" class="field__hint wrap-anywhere">{{ p.description }}</p>
      <p v-else-if="mood === 'none' || mood === 'shared'" class="field__hint">{{ $t(mood === 'none' ? 'acct.noneNote' : 'acct.sharedNote') }}</p>
      <p v-if="plain && p.account.error" class="err wrap-anywhere" role="alert">{{ p.account.error }}</p>
      <SignIn v-if="p.signIn" :base="base" :name="p.name" :sign-in="p.signIn" :hosts="p.hosts" :account="p.account" :no-oauth="p.noOauth" @done="x => emit('saved', x as MyPlugin | null)" />
      <form v-if="fields.length" class="form max-w-[520px]" @submit.prevent="save"><PluginField v-for="s in shown" :key="s.key" v-model="form[s.key]!" v-model:dropped="dropped" :s="s" :kept="p.hasSecrets.includes(s.key)" :issue="issues[s.key]" :said="said[s.key]" :hosts="p.hosts" :keep="s.required" /><div class="form__actions"><button class="btn btn--ghost" :disabled="busy || !dirty || Object.keys(issues).length > 0">{{ $t(p.signIn || p.account.state !== 'none' || p.own ? 'act.save' : 'acct.connect') }}</button><button v-if="plain && !p.own" type="button" class="btn btn--text" :disabled="busy" @click="asking = true">{{ $t('acct.leave') }}</button></div></form>
      <div v-if="p.hasAgent || p.ownAgent" class="flex items-center gap-6"><span class="set__main"><span class="set__name">{{ $t('acct.agent') }}</span><span class="set__note">{{ $t('acct.agentNote') }}</span></span><Toggle :model-value="p.ownAgent" :label="$t('acct.agent')" @update:model-value="viaMine" /></div>
      <div v-if="p.own && (p.commonAgent || p.viaAgent)" class="flex items-center gap-6"><span class="set__main"><span class="set__name">{{ $t('myPlugin.viaCommon') }}</span><span class="set__note">{{ $t('myPlugin.viaCommonNote') }}</span></span><Toggle :model-value="p.viaAgent" :label="$t('myPlugin.viaCommon')" @update:model-value="v => set({ viaAgent: v })" /></div>
      <div v-if="p.own" class="flex items-center gap-6"><span class="set__main"><span class="set__name">{{ $t('myPlugin.on') }}</span></span><Toggle :model-value="p.enabled" :label="$t('myPlugin.on')" :disabled="busy" @update:model-value="v => set({ enabled: v })" /></div>
      <div v-if="!['none', 'off'].includes(mood) || p.own" class="grid justify-items-start gap-2"><span class="flex flex-wrap items-center gap-2"><button v-if="!['none', 'off'].includes(mood)" type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="check"><Ic :n="busy ? 'ph:circle-notch' : 'ph:pulse'" :class="{ spin: busy }" /><span>{{ $t('admin.test') }}</span></button><button v-if="p.own && p.update" type="button" class="btn btn--ghost btn--sm" @click="updating = true">{{ $t('plugin.update') }}</button><button v-if="p.own" type="button" class="btn btn--text btn--sm" :disabled="busy" @click="asking = true">{{ $t('act.delete') }}</button></span><p v-if="checked" class="err wrap-anywhere" role="alert">{{ checked }}</p></div>
    </div>
    <Confirm v-model:open="asking" :title="$t(p.own ? 'myPlugin.dropQ' : 'acct.leaveQ', { name: p.name })" :text="$t(p.own ? 'myPlugin.dropText' : 'acct.leaveText')" :action="$t(p.own ? 'act.delete' : 'acct.leave')" :busy="busy" @confirm="drop" />
    <MyCatalog v-if="p.own" v-model:open="updating" :update="p.key" @done="emit('saved', null)" />
  </div>
</template>

<style scoped>
.myacct + .myacct { border-top: 1px solid var(--hair); }
.myacct .line { border: 0; width: 100%; }
.myacct__in { display: grid; gap: 20px; padding: 4px 0 24px 46px; }
@media (max-width: 699px) { .myacct__in { padding-left: 0; } }
</style>

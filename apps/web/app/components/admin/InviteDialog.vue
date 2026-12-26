<script setup lang="ts">
import type { Invite, Preset } from '~/api/types'
// Новое приглашение: набор, срок — и готовая ссылка с QR-кодом. Показываем её один раз
const open = defineModel<boolean>('open', { required: true })
const props = defineProps<{ presets: Preset[] }>()
const emit = defineEmits<{ done: [] }>()
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const { busy, act } = useAct()
const facts = useAccessFacts()
const made = shallowRef<Invite | null>(null)
const form = reactive({ name: '', presetId: '', access: accessOf({}), accessDays: '', uses: '1', expires: '7' })
function take(p?: Preset) { form.presetId = p?.id ?? ''; form.access = accessOf(p ?? {}) }
watch(open, (o) => { if (o) { made.value = null; Object.assign(form, { name: '', accessDays: '', uses: '1', expires: '7' }); take(props.presets[0]) } }, { immediate: true })
watch(() => props.presets, (p) => { if (!form.presetId) take(p[0]) })
/** Поправили руками — это уже не набор */
const tweak = async (x: Partial<Access>) => { form.access = { ...form.access, ...x }; form.presetId = '' }
const num = (v: string) => (v ? Number(v) : null)
const days = (list: number[], none: string) => [...list.map(n => ({ value: String(n), label: t('inv.days', n) })), { value: '', label: none }]
const create = () => act(async () => {
  const a = form.access
  made.value = await invitePost({ name: form.name.trim() || undefined, presetId: form.presetId || undefined, roles: a.roles, libraryIds: a.libraryIds, maxAge: a.maxAge, limits: a.limits, accessDays: num(form.accessDays), uses: num(form.uses), expiresInDays: num(form.expires) })
  emit('done')
})
const canShare = 'share' in navigator
const copy = async () => { try { await navigator.clipboard.writeText(made.value!.url!); ui.toast(t('inv.copied')) } catch { ui.toast(t('inv.copyFailed')) } }
const share = () => navigator.share({ url: made.value!.url!, title: t('inv.joinPage') }).catch(() => {})
</script>

<template>
  <Modal v-model:open="open" :title="$t(made ? 'inv.ready' : 'inv.new')">
    <div v-if="made?.url" class="invited">
      <QrCode class="invited__qr" :text="made.url" :label="$t('inv.qr')" />
      <div class="invited__main"><p class="field__hint">{{ $t('inv.readyText') }}</p>
        <input class="input input--sm" readonly :value="made.url" :aria-label="$t('inv.link')" @focus="($event.target as HTMLInputElement).select()">
        <div class="form__actions"><button type="button" class="btn btn--play" @click="copy"><Ic n="ph:copy" /><span>{{ $t('inv.copy') }}</span></button><button v-if="canShare" type="button" class="btn btn--ghost" @click="share"><Ic n="ph:share-network" /><span>{{ $t('inv.share') }}</span></button></div>
        <p class="field__hint"><Dots :parts="[made.uses ? $t('inv.uses', made.uses) : $t('inv.usesAny'), made.expiresAt ? $t('ppl.until', { date: fmt.date(made.expiresAt) }) : $t('inv.noEnd')]" /></p></div>
    </div>
    <form v-else class="form" @submit.prevent="create">
      <div class="field"><span class="field__label">{{ $t('inv.access') }}</span><div class="chips"><button v-for="p in presets" :key="p.id" type="button" class="chip" :aria-pressed="form.presetId === p.id" @click="take(p)">{{ p.name }}</button><span v-if="!form.presetId" class="chip">{{ $t('inv.custom') }}</span></div><span class="field__hint"><Dots :parts="facts(form.access)" /></span></div>
      <div class="form__row"><div class="field"><span class="field__label">{{ $t('inv.expires') }}</span><Pick v-model="form.expires" wide :label="$t('inv.expires')" :options="days([1, 3, 7, 30], $t('inv.noEnd'))" /></div><div class="field"><span class="field__label">{{ $t('inv.for') }}</span><Pick v-model="form.uses" wide :label="$t('inv.for')" :options="[...[1, 2, 5, 10].map(n => ({ value: String(n), label: $t('ovw.people', n) })), { value: '', label: $t('inv.usesAny') }]" /></div></div>
      <div class="form__row"><div class="field"><span class="field__label">{{ $t('inv.period') }}</span><Pick v-model="form.accessDays" wide :label="$t('inv.period')" :options="days([1, 7, 30, 90, 365], $t('inv.forever'))" /></div><label class="field"><span class="field__label">{{ $t('inv.name') }}</span><input v-model="form.name" class="input" maxlength="80" :placeholder="$t('inv.nameHint')"></label></div>
      <details class="fold"><summary>{{ $t('inv.more') }}<Ic n="ph:caret-down" /></summary><AccessFields :value="form.access" :apply="tweak" quiet /></details>
      <div class="form__actions"><button class="btn btn--play" :disabled="busy">{{ $t('inv.create') }}</button></div>
    </form>
  </Modal>
</template>

<script setup lang="ts">
import type { PluginSetting } from '~/api/types'
// Одно поле из описания плагина. Подписи пришли от него же, поэтому любой длины
const props = defineProps<{ s: PluginSetting, /** секрет уже сохранён */ kept: boolean, issue?: PluginIssue, /** что сказал про поле сервер или сам плагин */ said?: string, /** адреса плагина: из файла с cookie берётся только их */ hosts?: string[], /** какой из них выбран */ host?: string[], /** стереть отдельно нельзя: для этого есть «Отключить» */ keep?: boolean }>()
const model = defineModel<string | boolean | string[]>({ required: true })
const dropped = defineModel<string[]>('dropped', { required: true })
const text = computed({ get: () => String(model.value), set: (v: string) => { model.value = v } })
const flag = computed({ get: () => model.value === true, set: (v: boolean) => { model.value = v } })
const gone = computed(() => dropped.value.includes(props.s.key))
const drop = () => { text.value = ''; dropped.value = gone.value ? dropped.value.filter(k => k !== props.s.key) : [...dropped.value, props.s.key] }
const hint = computed(() => (props.s.default == null ? '' : Array.isArray(props.s.default) ? props.s.default.join('\n') : String(props.s.default)))
const many = computed(() => (Array.isArray(model.value) ? model.value : []))
const toggle = (v: string) => { model.value = many.value.includes(v) ? many.value.filter(x => x !== v) : [...many.value, v] }
const cookies = computed(() => isCookieField(props.s) && !!props.hosts?.length)
const area = computed(() => props.s.kind === 'list' || props.s.kind === 'text-long')
const { t } = useI18n()
const wrong = computed(() => (props.issue === 'number' ? t('plugin.notNumber') : props.issue === 'range' ? (props.s.min == null ? t('plg.atMost', { b: props.s.max }) : props.s.max == null ? t('plg.atLeast', { a: props.s.min }) : t('adm.range', { a: props.s.min, b: props.s.max })) : props.said))
/** Нечего подставить — «не выбрано» видно отдельной строкой */
const options = computed(() => { const o = props.s.options ?? []; return o.some(x => !x.value) || props.s.default != null ? o : [{ value: '', label: '—' }, ...o] })
</script>

<template>
  <div v-if="s.kind === 'switch'" :id="`plug-${s.key}`" class="flex items-center gap-6"><span class="set__main"><span class="set__name wrap-anywhere">{{ s.label }}</span><span v-if="s.note" class="set__note wrap-anywhere">{{ s.note }}</span></span><Toggle v-model="flag" :label="s.label" /></div>
  <component :is="s.kind === 'choice' || cookies ? 'div' : 'label'" v-else :id="`plug-${s.key}`" class="field">
    <span class="field__label wrap-anywhere">{{ s.label }}<span v-if="s.required" class="text-amber" aria-hidden="true"> *</span></span>
    <span v-if="s.many" class="chips" role="group" :aria-label="s.label"><button v-for="o in s.options ?? []" :key="o.value" type="button" class="chip" :aria-pressed="many.includes(o.value)" @click="toggle(o.value)"><Ic v-if="many.includes(o.value)" n="ph:check" />{{ o.label }}</button></span>
    <Pick v-else-if="s.kind === 'choice'" v-model="text" wide :label="s.label" :options="options" />
    <CookieInput v-else-if="cookies" v-model="text" :label="s.label" :hosts="hosts!" :first="host" :kept="kept" :disabled="gone" :required="s.required && !kept" />
    <input v-else-if="s.kind === 'secret'" v-model="text" class="input" type="password" autocomplete="off" :disabled="gone" :required="s.required && !kept" :placeholder="kept && !gone ? $t('admin.keyKept') : ''">
    <textarea v-else-if="area" v-model="text" class="input" :class="{ 'min-h-[76px]!': s.kind === 'list' }" spellcheck="false" :placeholder="hint" :aria-invalid="!!wrong" />
    <input v-else v-model="text" class="input" :class="{ 'max-w-[200px]': s.kind === 'number' }" :inputmode="s.kind === 'number' ? 'decimal' : undefined" autocomplete="off" spellcheck="false" :placeholder="hint" :aria-required="s.required" :aria-invalid="!!wrong">
    <span v-if="wrong" class="err text-[13px]!" role="alert">{{ wrong }}</span>
    <span v-if="s.kind === 'list'" class="field__hint">{{ $t('plg.perLine') }}</span>
    <span v-if="s.note || (s.kind === 'secret' && kept && !keep)" class="field__hint wrap-anywhere">{{ s.note }} <button v-if="s.kind === 'secret' && kept && !keep" type="button" class="link" @click.prevent="drop">{{ $t(gone ? 'act.undo' : 'plugin.drop') }}</button></span>
  </component>
</template>

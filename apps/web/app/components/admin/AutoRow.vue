<script setup lang="ts">
import type { FieldKind, FieldValue } from '~/utils/adminMap'
import { ApiFailure } from '~/api/client'
// Строка настройки: сохраняется сама, говорит об этом на месте и даёт вернуть как было. Ошибка — у поля
const props = withDefaults(defineProps<{
  name: string, note?: string | null, kind: FieldKind, value: FieldValue
  save: (v: FieldValue) => Promise<unknown>
  options?: { value: string, label: string }[]
  min?: number, max?: number, step?: number, unit?: string, scale?: number
  /** Пустое число — «без предела»; подпись пустого поля */
  empty?: string
  placeholder?: string
  /** Для даты: раньше нельзя */
  minDate?: string
  /** Секрет уже сохранён: значение не показываем никогда */
  kept?: boolean
  disabled?: boolean
  /** Строку нашли поиском */
  lit?: boolean
  /** Внутри формы: сохраняет она, а не строка */
  quiet?: boolean
}>(), { scale: 1, step: 1 })
const { t, locale } = useI18n()
const fmt = useFmt()
const uid = useId()
const state = ref<'' | 'busy' | 'saved'>('')
const problem = ref('')
let was: FieldValue = null
let timer: ReturnType<typeof setTimeout> | undefined

const show = (v: FieldValue) => (props.kind === 'secret' || v == null ? '' : props.kind === 'number' ? String(Number((Number(v) / props.scale).toFixed(3))).replace('.', locale.value === 'en' ? '.' : ',') : String(v))
const draft = ref(show(props.value))
/** Пока человек печатает, ответ сервера черновик не трогает */
const typing = ref(false)
watch(() => props.value, (v) => { if (!typing.value) draft.value = show(v) })
const on = computed(() => props.value === true)
/** Список из чисел отдаёт числа; пустой выбор — «без предела» */
const numeric = computed(() => !!props.options?.length && props.options.every(o => /^\d*$/.test(o.value)))

async function commit(v: FieldValue, back = false) {
  clearTimeout(timer)
  was = props.value
  state.value = 'busy'
  problem.value = ''
  try {
    await props.save(v)
    state.value = back || props.quiet ? '' : 'saved'
    draft.value = show(v)
    if (state.value) timer = setTimeout(() => { state.value = '' }, 6000)
  }
  catch (e) {
    state.value = ''
    problem.value = e instanceof ApiFailure || e instanceof Error ? fmt.error(e) : t('err.common')
  }
}
function done() {
  typing.value = false
  const text = draft.value.trim()
  if (props.kind === 'secret') { if (text) commit(text); return }
  if (props.kind !== 'number') {
    if (text !== (props.value ?? '')) commit(text || null)
    else problem.value = ''
    return
  }
  if (!text && props.empty) { if (props.value != null) commit(null); else problem.value = ''; return }
  const n = Number(text.replace(',', '.'))
  if (!text || !Number.isFinite(n)) { problem.value = t('adm.needNumber'); return }
  if ((props.min != null && n < props.min) || (props.max != null && n > props.max)) { problem.value = t('adm.range', { a: props.min, b: props.max }); return }
  const v = Math.round(n * props.scale * 1000) / 1000
  if (v !== props.value) commit(v)
  else problem.value = ''
}
function esc() { typing.value = false; draft.value = show(props.value); problem.value = '' }
const undo = () => commit(was, true)
onScopeDispose(() => clearTimeout(timer))
</script>

<template>
  <div class="set auto" :class="{ 'auto--long': kind === 'long', 'is-lit': lit }">
    <div class="set__main">
      <span class="set__name"><label :for="uid">{{ name }}</label><span class="auto__say" role="status"><template v-if="state === 'busy'"><Ic n="ph:circle-notch" class="spin" /><span class="sr-only">{{ $t('adm.saving') }}</span></template><template v-else-if="state === 'saved'"><Ic n="ph:check" />{{ $t('admin.saved') }}<button v-if="kind !== 'secret'" type="button" class="auto__undo" @click="undo">{{ $t('act.undo') }}</button></template></span></span>
      <span v-if="note" :id="`${uid}n`" class="set__note">{{ note }}</span>
      <slot />
      <span v-if="problem" :id="`${uid}e`" class="err auto__err" role="alert">{{ problem }}</span>
    </div>
    <Toggle v-if="kind === 'switch'" :id="uid" :model-value="on" :label="name" :disabled="disabled || state === 'busy'" @update:model-value="commit" />
    <Pick v-else-if="kind === 'choice'" :id="uid" :model-value="value == null ? '' : String(value)" :label="name" :options="options ?? []" :disabled="disabled" @update:model-value="commit($event === '' ? null : numeric ? Number($event) : $event)" />
    <textarea v-else-if="kind === 'long'" :id="uid" v-model="draft" class="input auto__area" :disabled="disabled" :placeholder="placeholder" :aria-describedby="note ? `${uid}n` : undefined" :aria-invalid="!!problem" @focus="typing = true" @change="done" @keydown.esc.stop="esc" />
    <span v-else class="set__end auto__field" :class="{ 'auto__field--num': kind === 'number', 'auto__field--date': kind === 'date' }">
      <input :id="uid" v-model="draft" class="input input--sm" :type="kind === 'secret' ? 'password' : kind === 'date' ? 'date' : 'text'" :inputmode="kind === 'number' ? 'decimal' : undefined" autocomplete="off" spellcheck="false" :min="minDate" :disabled="disabled" :placeholder="kind === 'secret' && kept ? $t('admin.keyKept') : kind === 'number' ? empty : placeholder" :aria-describedby="note ? `${uid}n` : undefined" :aria-invalid="!!problem" @focus="typing = true" @change="done" @keydown.enter.prevent="done" @keydown.esc.stop="esc">
      <span v-if="unit" class="auto__unit">{{ unit }}</span>
    </span>
  </div>
</template>

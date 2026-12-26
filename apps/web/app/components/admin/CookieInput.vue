<script setup lang="ts">
// Cookie файлом, таблицей или строкой: что нужно сайту, выбирает браузер, остальное никуда не уходит
const props = defineProps<{ label: string, hosts: string[], /** выбранный адрес, если у сайта несколько */ first?: string[], kept?: boolean, disabled?: boolean, required?: boolean }>()
const model = defineModel<string>({ required: true })
/** Что взяли из файла: адрес и срок нужны тому, кто отправляет */
const emit = defineEmits<{ taken: [CookieTaken | null] }>()
const { t } = useI18n()
const fmt = useFmt()
const over = ref(false)
const taken = shallowRef<CookieTaken | null>(null)
const problem = ref<CookieProblem | 'big' | null>(null)
const MAX = 5 << 20
watch(taken, x => emit('taken', x))
// Стёрли, сохранили или правят руками — прежняя подпись уже не о том
watch(model, (v) => { if (v !== taken.value?.line) taken.value = null })
// Сменили адрес сайта: взятое для прежнего не подойдёт
let last = ''
watch(() => [props.hosts, props.first].join('|'), () => { if (last && taken.value) read(last) })

function read(text: string) {
  const got = takeCookies(readCookies(text), props.hosts, props.first)
  problem.value = typeof got === 'string' ? got : null
  taken.value = typeof got === 'string' ? null : got
  model.value = typeof got === 'string' ? '' : got.line
  last = text
}
async function file(f?: File | null) {
  if (!f || props.disabled) return
  if (f.size > MAX) { problem.value = 'big'; return }
  read(await f.text())
}
function pick(e: Event) { const el = e.target as HTMLInputElement; file(el.files?.[0]); el.value = '' }
function paste(e: ClipboardEvent) {
  const text = e.clipboardData?.getData('text/plain') ?? ''
  // Кусок, который дописывают в середину, — не выгрузка
  if (!readCookies(text).length) return
  e.preventDefault()
  read(text)
}
const site = computed(() => taken.value?.host ?? props.first?.[0] ?? props.hosts[0]?.replace(/^\*\./, '') ?? '')
const term = computed(() => (taken.value?.until ? t('cookie.until', { date: fmt.date(new Date(taken.value.until).toISOString(), { day: 'numeric', month: 'long', year: 'numeric' }) }) : ''))
</script>

<template>
  <span class="cookie" :class="{ 'is-over': over && !disabled }" @dragover.prevent="over = true" @dragleave="over = false" @drop.prevent="over = false; file($event.dataTransfer?.files[0])">
    <input v-model="model" class="input" type="password" autocomplete="off" spellcheck="false" :disabled="disabled" :required="required" :placeholder="kept && !disabled ? $t('admin.keyKept') : $t('cookie.paste')" :aria-label="label" :aria-invalid="!!problem" @paste="paste" @input="problem = null">
    <span class="btn btn--ghost cookie__pick" :class="{ 'is-off': disabled }"><Ic n="ph:file-arrow-up" /><span>{{ $t('cookie.pick') }}</span><input type="file" class="cookie__file" accept=".txt,.json,.csv,.tsv,text/plain,application/json" :disabled="disabled" :aria-label="$t('cookie.pick')" @change="pick"></span>
  </span>
  <span v-if="problem" class="err text-[13px]!" role="alert">{{ $t(`cookie.${problem}`, { site }) }}</span>
  <span v-else-if="taken" class="field__hint flex items-center gap-1.5 text-fg-2!" role="status"><Ic n="ph:check" class="text-amber flex-none" /><span class="wrap-anywhere">{{ taken.host ? $t('cookie.taken', { n: taken.names.length, site: taken.host }) : $t('cookie.takenAny', { n: taken.names.length }) }}{{ term && `, ${term}` }}</span></span>
  <span v-else class="field__hint">{{ $t('cookie.note') }}</span>
</template>

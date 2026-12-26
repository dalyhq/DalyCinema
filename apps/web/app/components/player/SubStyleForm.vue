<script setup lang="ts">
import type { SubtitleStyle } from '~/api/types'
// Вид субтитров с образцом: одна форма в плеере и в настройках. Видно сразу, сохраняется, когда перестали двигать
const props = defineProps<{ /** образец не нужен: субтитры видны на самом видео */ bare?: boolean }>()
const auth = useAuth()
const { act } = useAct()
const own = ref<SubtitleStyle>({ ...auth.prefs.subtitleStyle })
const live = defineModel<SubtitleStyle | null>('live', { default: null })
let last = JSON.stringify(own.value)
const save = useDebounceFn(() => { const now = JSON.stringify(own.value); if (now !== last) { last = now; act(() => auth.saveSettings({ subtitleStyle: { ...own.value } })) } }, 600)
watch(own, (v) => { live.value = { ...v }; save() }, { deep: true })
onBeforeUnmount(() => { const now = JSON.stringify(own.value); if (now !== last) auth.saveSettings({ subtitleStyle: { ...own.value } }).catch(() => {}) })
const COLORS = ['#ffffff', '#f3e9c8', '#ffe45c', '#9fe8ff', '#b7f5b0']
const FONTS = ['default', 'serif', 'mono', 'casual'] as const
const EDGES = ['outline', 'shadow', 'none'] as const
const plain = computed(() => JSON.stringify(own.value) === JSON.stringify(SUB_STYLE))
</script>

<template>
  <div class="substyle">
    <div v-if="!props.bare" class="substyle__see" :style="subCss(own)" aria-hidden="true"><div class="sub-line"><p>{{ $t('subst.sample') }}</p><p>{{ $t('subst.sample2') }}</p></div></div>
    <label class="rangef"><span class="rangef__l">{{ $t('subst.size') }}</span><input v-model.number="own.size" class="range" type="range" min="50" max="250" step="10" @keydown.stop><output>{{ own.size }} %</output></label>
    <label class="rangef"><span class="rangef__l">{{ $t('subst.position') }}</span><input v-model.number="own.position" class="range" type="range" min="0" max="40" step="1" @keydown.stop><output>{{ own.position }} %</output></label>
    <label class="rangef"><span class="rangef__l">{{ $t('subst.back') }}</span><input v-model.number="own.opacity" class="range" type="range" min="0" max="1" step="0.1" @keydown.stop><output>{{ Math.round(own.opacity * 100) }} %</output></label>
    <div class="rangef"><span class="rangef__l">{{ $t('subst.color') }}</span><div class="swatches" role="radiogroup" :aria-label="$t('subst.color')"><button v-for="(c, i) in COLORS" :key="c" type="button" role="radio" class="swatch" :style="{ background: c }" :aria-checked="own.color === c" :aria-label="$t('subst.colorN', { n: i + 1 })" @click="own.color = c" /><label class="swatch swatch--own" :title="$t('subst.colorOwn')" :aria-checked="!COLORS.includes(own.color)" :style="COLORS.includes(own.color) ? undefined : { background: own.color }"><Ic v-if="COLORS.includes(own.color)" n="ph:eyedropper" /><input v-model="own.color" type="color" :aria-label="$t('subst.colorOwn')"></label></div></div>
    <div class="rangef"><span class="rangef__l">{{ $t('subst.font') }}</span><div class="chips" role="radiogroup" :aria-label="$t('subst.font')"><button v-for="f in FONTS" :key="f" type="button" role="radio" class="chip" :aria-checked="own.font === f" @click="own.font = f">{{ $t(`subst.fonts.${f}`) }}</button></div></div>
    <div class="rangef"><span class="rangef__l">{{ $t('subst.outline') }}</span><div class="chips" role="radiogroup" :aria-label="$t('subst.outline')"><button v-for="e in EDGES" :key="e" type="button" role="radio" class="chip" :aria-checked="own.outline === e" @click="own.outline = e">{{ $t(`subst.edges.${e}`) }}</button></div></div>
    <p class="field__hint">{{ $t('subst.ass') }} <button v-if="!plain" type="button" class="btn btn--text" @click="own = { ...SUB_STYLE }">{{ $t('subst.reset') }}</button></p>
  </div>
</template>

<script setup lang="ts">
import type { FieldValue, SettingDef } from '~/utils/adminMap'
// Одна настройка сервера по описанию из карты
const props = defineProps<{ def: SettingDef, lit?: boolean, /** что говорит система: доступные ускорители */ hw?: { active: string, available: string[] } | null }>()
const { t, te, locale } = useI18n()
const store = useServerSettings()
const id = computed(() => settingId(props.def))
const secret = computed(() => props.def.kind === 'secret')
const value = computed<FieldValue>(() => (secret.value || !store.data ? null : pick(store.data, props.def.path) ?? null))
const kept = computed(() => secret.value && !!(props.def.path === 'gifKey' ? store.data?.gifConfigured : store.data?.tmdbConfigured))
const langName = (c: string) => { const n = new Intl.DisplayNames([locale.value], { type: 'language' }).of(c) ?? c; return n[0]!.toLocaleUpperCase(locale.value) + n.slice(1) }
const options = computed(() => {
  const own = props.def.path === 'hwaccel' ? ['auto', ...(props.hw?.available ?? []), 'software'] : props.def.options ?? []
  // Значение, которого нет в списке, всё равно показываем: его могли задать не здесь
  return [...new Set([...own, ...(value.value == null ? [] : [value.value])])].map((v) => {
    const key = `cfg.o.${id.value}.${v}`
    return { value: String(v), label: props.def.path === 'metadataLang' ? langName(String(v)) : te(key) ? t(key) : String(v) }
  })
})
const note = computed(() => {
  if (props.def.path === 'hwaccel' && props.hw) return t('admin.hwNow', { name: props.hw.active })
  const key = `cfg.f.${id.value}.note`
  return te(key) ? t(key) : null
})
</script>

<template><AutoRow :id="id" :name="$t(`cfg.f.${id}.name`)" :note="note" :kind="def.kind" :value="value" :save="v => store.patch(def.path, v)" :options="options" :min="def.min" :max="def.max" :scale="def.scale" :unit="def.unit && $t(`cfg.unit.${def.unit}`)" :empty="def.empty ? $t('cfg.noLimit') : undefined" :kept="kept" :lit="lit" /></template>

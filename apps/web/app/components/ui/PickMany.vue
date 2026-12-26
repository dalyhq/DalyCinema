<script setup lang="ts">
import { ListboxContent, ListboxFilter, ListboxItem, ListboxRoot, PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from 'reka-ui'
// Несколько значений из списка: с числами и поиском, когда вариантов много
const props = defineProps<{ options: { value: string, label: string, count?: number }[], label: string, /** как показать выбранное на кнопке */ say?: (names: string) => string }>()
const model = defineModel<string[]>({ required: true })
const open = ref(false)
const q = ref('')
watch(open, (o) => { if (o) q.value = '' })
const many = computed(() => props.options.length > 12)
/** Выбранное, которого в вариантах уже нет, остаётся на виду: иначе его не снять */
const all = computed(() => [...model.value.filter(v => !props.options.some(o => o.value === v)).map(v => ({ value: v, label: facetName(v), count: 0 })), ...props.options])
const shown = computed(() => { const s = q.value.trim().toLowerCase(); return s ? all.value.filter(o => o.label.toLowerCase().includes(s)) : all.value })
const inner = computed({ get: () => model.value, set: (v) => { model.value = v as string[] } })
const text = computed(() => {
  const names = model.value.map(v => all.value.find(o => o.value === v)?.label ?? facetName(v))
  if (!names.length) return props.label
  const short = names.length > 1 ? `${names[0]} +${names.length - 1}` : names[0]!
  return props.say?.(short) ?? short
})
</script>

<template>
  <PopoverRoot v-model:open="open">
    <PopoverTrigger class="select" :class="{ 'is-set': model.length }" :aria-label="model.length ? `${label}: ${text}` : label"><span>{{ text }}</span><Ic n="ph:caret-down" /></PopoverTrigger>
    <PopoverPortal>
      <PopoverContent class="pop pop--many" :side-offset="6" align="start" :collision-padding="12">
        <ListboxRoot v-model="inner" multiple>
          <ListboxFilter v-if="many" v-model="q" class="input input--sm pop__find" :placeholder="$t('cat.find')" :aria-label="$t('cat.find')" auto-focus />
          <ListboxContent class="pop__list" :aria-label="label">
            <ListboxItem v-for="o in shown" :key="o.value" :value="o.value" class="pop__item"><span class="tick"><Ic n="ph:check-bold" /></span><span class="pop__name">{{ o.label }}</span><span v-if="o.count" class="pop__count">{{ o.count }}</span></ListboxItem>
          </ListboxContent>
          <p v-if="!shown.length" class="pop__none">{{ $t('cat.noOption') }}</p>
        </ListboxRoot>
      </PopoverContent>
    </PopoverPortal>
  </PopoverRoot>
</template>

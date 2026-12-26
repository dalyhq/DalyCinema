<script setup lang="ts" generic="V extends string">
import { SelectContent, SelectItem, SelectItemText, SelectPortal, SelectRoot, SelectTrigger, SelectViewport } from 'reka-ui'
defineOptions({ inheritAttrs: false })
// Выпадающий выбор. Пустое значение у Reka запрещено — прячем его за «—»
const props = defineProps<{ options: { value: V, label: string, count?: number }[], label: string, showLabel?: boolean, wide?: boolean, neutral?: V, /** пока ничего не выбрано — название вместо значения */ bare?: boolean }>()
const model = defineModel<V>({ required: true })
const EMPTY = '—'
const inner = computed({ get: () => model.value || EMPTY, set: (v: string) => { model.value = (v === EMPTY ? '' : v) as V } })
const current = computed(() => props.bare && model.value === props.neutral ? props.label : props.options.find(o => o.value === model.value)?.label ?? model.value)
</script>

<template>
  <SelectRoot v-model="inner">
    <SelectTrigger v-bind="$attrs" class="select" :class="{ 'select--wide': wide, 'is-set': neutral !== undefined && model !== neutral }" :aria-label="label">
      <span><b v-if="showLabel">{{ label }}: </b>{{ current }}</span><Ic n="ph:caret-down" />
    </SelectTrigger>
    <SelectPortal>
      <SelectContent class="pop" position="popper" :side-offset="6" align="start" :collision-padding="12">
        <SelectViewport>
          <SelectItem v-for="o in options" :key="o.value" :value="o.value || EMPTY" class="pop__item">
            <SelectItemText>{{ o.label }}</SelectItemText>
            <span v-if="o.count != null" class="pop__count">{{ o.count }}</span>
            <Ic v-if="o.value === model" n="ph:check" />
          </SelectItem>
        </SelectViewport>
      </SelectContent>
    </SelectPortal>
  </SelectRoot>
</template>

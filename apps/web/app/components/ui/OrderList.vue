<script setup lang="ts">
// Порядок предпочтения: выше — важнее. Ручку тянут пальцем или мышью, с клавиатуры — стрелками
const props = defineProps<{ options: { value: string, label: string, /** постер строки */ image?: string | null }[], label: string, /** подпись выбора, которым добавляют */ add?: string }>()
const model = defineModel<string[]>({ required: true })
const option = (v: string) => props.options.find(o => o.value === v)
const name = (v: string) => option(v)?.label ?? v
const { list, said, dragged, grip } = useReorder(model, name)
const rest = computed(() => props.options.filter(o => !list.value.includes(o.value)))
</script>

<template>
  <ol class="lines order" :aria-label="label">
    <li v-for="(v, i) in list" :key="v" class="line order__row" :class="{ 'is-dragged': dragged(v) }" :style="dragged(v) || undefined">
      <button type="button" class="icon-btn icon-btn--sm order__grip" :aria-label="$t('order.move', { name: name(v) })" v-on="grip(v)"><Ic n="ph:dots-six-vertical" /></button>
      <span class="order__n">{{ i + 1 }}</span><slot name="mark" :value="v" /><span v-if="option(v)?.image !== undefined" class="req__img order__img"><Art :src="option(v)?.image" :w="80" title="" /></span><span class="line__main"><span class="line__name">{{ name(v) }}</span></span>
      <button type="button" class="icon-btn icon-btn--sm" :aria-label="$t('settings.remove', { name: name(v) })" @click="model = list.filter(x => x !== v)"><Ic n="ph:x" /></button>
    </li>
  </ol>
  <p class="sr-only" aria-live="polite">{{ said }}</p>
  <Pick v-if="add && rest.length" class="mt-3" model-value="" :label="add" :options="[{ value: '', label: add }, ...rest]" @update:model-value="$event && (model = [...list, $event])" />
</template>

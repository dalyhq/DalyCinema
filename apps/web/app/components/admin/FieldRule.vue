<script setup lang="ts">
import type { IndexerField, IndexerKind } from '~/api/types'
// Правило одного поля: где взять. Обработка (regex, шаблон) раскрывается, когда нужна
defineProps<{ label: string, kind: IndexerKind, placeholder?: string, required?: boolean }>()
const model = defineModel<Required<IndexerField>>({ required: true })
const more = ref(!!(model.value.regex || model.value.template))
</script>

<template>
  <div class="rule">
    <span class="rule__label">{{ label }}<span v-if="required" class="text-amber" aria-hidden="true"> *</span></span>
    <input v-model="model.select" class="input input--sm font-mono" :aria-label="label" :placeholder="placeholder" spellcheck="false" autocapitalize="off">
    <input v-if="kind !== 'json'" v-model="model.attr" class="input input--sm font-mono rule__attr" :aria-label="`${label}: ${$t('source.attr')}`" :placeholder="$t('source.attr')" spellcheck="false" autocapitalize="off">
    <button type="button" class="icon-btn icon-btn--sm" :aria-expanded="more" :aria-label="$t('source.refine', { name: label })" :title="$t('source.refine', { name: label })" @click="more = !more"><Ic n="ph:sliders-horizontal" /></button>
    <div v-if="more" class="rule__more"><input v-model="model.regex" class="input input--sm font-mono" :aria-label="$t('source.regex')" :placeholder="$t('source.regex')" spellcheck="false" autocapitalize="off"><input v-model="model.template" class="input input--sm font-mono" :aria-label="$t('source.template')" :placeholder="$t('source.template', { v: '{value}' })" spellcheck="false" autocapitalize="off"></div>
  </div>
</template>

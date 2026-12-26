<script setup lang="ts">
// Обычное поле: cookie бывают и из другого браузера, поэтому само не заполняется
defineProps<{ said?: string }>()
const model = defineModel<string>({ required: true })
const take = () => { model.value = navigator.userAgent }
</script>

<template>
  <div class="field"><label class="field__label" for="acct-ua">User-Agent</label><input id="acct-ua" v-model="model" class="input" autocomplete="off" spellcheck="false" :aria-invalid="!!said"><span v-if="said" class="err text-[13px]!" role="alert">{{ said }}</span><span class="field__hint">{{ $t('acct.uaNote') }} <button type="button" class="link" @click="take">{{ $t('acct.uaTake') }}</button></span></div>
</template>

<script setup lang="ts">
// «Сообщить о проблеме»: открывается из настроек, меню и плеера
const problem = useProblem()
</script>

<template>
  <Modal v-model:open="problem.open" :title="$t('problem.title')">
    <form class="form" @submit.prevent="problem.send()">
      <label class="field"><span class="field__label">{{ $t('problem.what') }}</span><textarea v-model="problem.text" class="input" rows="5" maxlength="2000" required :placeholder="$t('problem.hint')" /></label>
      <p class="field__hint">{{ $t(problem.outside ? 'problem.toDevelopers' : 'problem.toAdmin') }}</p>
      <div class="form__actions"><button class="btn btn--play" :disabled="problem.busy || !problem.text.trim()">{{ $t('problem.send') }}</button><button type="button" class="btn btn--text" @click="problem.open = false">{{ $t('act.cancel') }}</button></div>
    </form>
  </Modal>
</template>

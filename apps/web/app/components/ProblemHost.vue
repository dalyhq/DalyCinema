<script setup lang="ts">
// «Сообщить о проблеме»: открывается из настроек, меню и плеера
const problem = useProblem()
const pasted = (e: ClipboardEvent) => {
  const file = [...e.clipboardData?.files ?? []].find(f => f.type.startsWith('image/'))
  if (file) { e.preventDefault(); void problem.attach(file) }
}
</script>

<template>
  <Modal v-model:open="problem.open" :title="$t('problem.title')">
    <form class="form" @submit.prevent="problem.send()" @paste="pasted">
      <label class="field"><span class="field__label">{{ $t('problem.what') }}</span><textarea v-model="problem.text" class="input" rows="5" maxlength="2000" required :placeholder="$t('problem.hint')" /></label>
      <div v-if="problem.shot" class="prob__pick"><img :src="`data:image/jpeg;base64,${problem.shot}`" :alt="$t('problem.shot')"><button type="button" class="btn btn--text" @click="problem.shot = ''">{{ $t('problem.noShot') }}</button></div>
      <label v-else class="btn btn--ghost btn--sm prob__add"><Ic n="ph:image" /><span>{{ $t('problem.addShot') }}</span><input type="file" accept="image/*" class="sr-only" :disabled="problem.busy" @change="problem.attach(($event.target as HTMLInputElement).files?.[0]); ($event.target as HTMLInputElement).value = ''"></label>
      <p class="field__hint">{{ $t(problem.outside ? 'problem.toDevelopers' : 'problem.toAdmin') }}</p>
      <p v-if="problem.shot" class="field__hint">{{ $t('problem.shotNote') }}</p>
      <div class="form__actions"><button class="btn btn--play" :disabled="problem.busy || !problem.text.trim()">{{ $t('problem.send') }}</button><button type="button" class="btn btn--text" @click="problem.open = false">{{ $t('act.cancel') }}</button></div>
    </form>
  </Modal>
</template>

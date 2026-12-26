<script setup lang="ts">
import type { ReportReason } from '~/api/types'
// «Пожаловаться» и «Заблокировать»: открываются из меню человека и сообщения
const safety = useSafety()
const reason = ref<ReportReason>('abuse')
const note = ref('')
const reporting = computed({ get: () => !!safety.reporting, set: (o) => { if (!o) safety.reporting = null } })
const blocking = computed({ get: () => !!safety.blocking, set: (o) => { if (!o) safety.blocking = null } })
watch(reporting, (o) => { if (o) { reason.value = 'abuse'; note.value = '' } })
// Имя остаётся в окне, пока оно закрывается
const whom = ref('')
watch(() => safety.blocking, (p) => { if (p) whom.value = p.name })
</script>

<template>
  <Modal v-model:open="reporting" :title="$t('safe.reportTitle', { name: safety.reporting?.name })">
    <form class="form" @submit.prevent="safety.report(reason, note)">
      <blockquote v-if="safety.reporting?.text" class="quote">{{ safety.reporting.text }}</blockquote>
      <fieldset class="radios"><legend class="sr-only">{{ $t('safe.why') }}</legend><label v-for="r in REPORT_REASONS" :key="r" class="radios__one"><input v-model="reason" type="radio" name="reason" :value="r"><span>{{ $t(`safe.reason.${r}`) }}</span></label></fieldset>
      <label class="field"><span class="field__label">{{ $t('safe.note') }}</span><textarea v-model="note" class="input" rows="2" maxlength="500" /></label>
      <div class="form__actions"><button class="btn btn--play" :disabled="safety.busy">{{ $t('safe.send') }}</button><button type="button" class="btn btn--text" @click="reporting = false">{{ $t('act.cancel') }}</button></div>
    </form>
  </Modal>
  <Confirm v-model:open="blocking" :title="$t('safe.blockQ', { name: whom })" :text="$t('safe.blockText')" :action="$t('safe.block')" :busy="safety.busy" @confirm="safety.block()" />
</template>

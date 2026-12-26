<script setup lang="ts">
import { api } from '~/api/client'
// Писем сервер не шлёт: ссылку для нового пароля администратор передаёт сам
const props = defineProps<{ id: string, name: string }>()
const open = defineModel<boolean>('open', { required: true })
const { t } = useI18n()
const ui = useUi()
const { busy, act } = useAct()
const url = ref('')
watch(open, () => { url.value = '' })
const make = () => act(async () => { url.value = (await api.post<{ url: string }>(`/admin/users/${props.id}/password-link`)).url })
const copy = async () => { try { await navigator.clipboard.writeText(url.value); ui.toast(t('inv.copied')) } catch { ui.toast(t('inv.copyFailed')) } }
</script>

<template>
  <Modal v-model:open="open" :title="$t('signin.linkQ', { name })">
    <p class="field__hint">{{ $t(url ? 'signin.linkReady' : 'signin.linkText') }}</p>
    <input v-if="url" class="input mt-4" readonly :value="url" :aria-label="$t('inv.link')" @focus="($event.target as HTMLInputElement).select()">
    <div class="form__actions mt-5"><button v-if="url" type="button" class="btn btn--play" @click="copy">{{ $t('inv.copy') }}</button><button v-else type="button" class="btn btn--play" :disabled="busy" @click="make">{{ $t('signin.linkDo') }}</button></div>
  </Modal>
</template>

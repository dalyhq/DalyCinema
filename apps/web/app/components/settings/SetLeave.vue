<script setup lang="ts">
import { api } from '~/api/client'
// Удаление аккаунта: тихо и в самом конце
const auth = useAuth()
const { busy, act } = useAct()
const asking = ref(false)
const leave = () => act(async () => {
  await usePush().forget()
  await api.del('/me')
  location.href = '/login'
})
</script>

<template>
  <section v-if="auth.me?.canDelete !== undefined" id="set-leave" class="sect">
    <SetRow id="delete" :name="$t('acct.remove')" :note="$t(auth.me.canDelete ? 'acct.note' : 'acct.last')"><button v-if="auth.me.canDelete" type="button" class="btn btn--text text-danger!" @click="asking = true">{{ $t('act.delete') }}</button></SetRow>
    <Confirm v-model:open="asking" :title="$t('acct.q')" :text="$t('acct.text')" :action="$t('acct.do')" :busy="busy" @confirm="leave" />
  </section>
</template>

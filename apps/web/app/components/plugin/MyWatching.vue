<script setup lang="ts">
import type { MyPlugin } from '~/api/types'
import { api } from '~/api/client'
const props = defineProps<{ p: MyPlugin }>()
const emit = defineEmits<{ saved: [p: MyPlugin] }>()
const { busy, act } = useAct()
/** Сперва человек видит, что именно узнает плагин */
const asking = ref(false)
const set = (watching: boolean) => act(async () => { emit('saved', await api.patch<MyPlugin>(`/me/plugins/${props.p.id}`, { watching })); asking.value = false })
</script>

<template>
  <SetRow :id="`watching-${p.id}`" :name="p.name" :note="p.site ? $t('acct.watchingTo', { site: p.site.replace(/^\*\./, '') }) : $t('acct.watchingHere')"><Toggle :model-value="!!p.watching" :label="p.name" :disabled="busy" @update:model-value="v => v ? asking = true : set(false)" /></SetRow>
  <Modal v-model:open="asking" :title="$t('acct.tellQ', { name: p.name })">
    <p class="state__text">{{ $t('acct.tells') }}</p>
    <ul class="can mt-4"><li v-for="[icon, key] in [['ph:play', 'watched'], ['ph:star', 'rated'], ['ph:bookmark-simple', 'listed'], ['ph:hash', 'ids']]" :key="key"><Ic :n="icon!" /><span>{{ $t(`acct.tell.${key}`) }}</span></li></ul>
    <p class="field__hint mt-4">{{ $t('acct.tellsNot') }}</p>
    <div class="form__actions mt-6"><button type="button" class="btn btn--play" :disabled="busy" @click="set(true)">{{ $t('acct.allow') }}</button><button type="button" class="btn btn--text" @click="asking = false">{{ $t('act.cancel') }}</button></div>
  </Modal>
</template>

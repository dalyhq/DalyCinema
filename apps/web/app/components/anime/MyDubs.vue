<script setup lang="ts">
import type { MyDubs } from '~/api/types'
import { api } from '~/api/client'
// Любимые студии озвучки: те же, что в настройках, но под рукой
const open = ref(false)
const { s, save, bind } = useSettings()
const studios = bind('audioStudios')
const all = shallowRef<{ id: string, name: string }[] | null>(null)
const ui = useUi()
const fmt = useFmt()
async function show() {
  open.value = true
  try { all.value ??= await api.get('/studios') }
  catch (e) { ui.toast(fmt.error(e)) }
}
// Человек и так смотрит в одной озвучке: на метке точка, в окне — вопрос. Отказ помнит сервер
const { data } = useLoad(() => api.get<MyDubs>('/anime/dubs'))
const done = ref(false)
const often = computed(() => (done.value || s.value.audioStudios.includes(data.value?.suggest?.id ?? '') ? null : data.value?.suggest))
function answer(yes: boolean) {
  const id = often.value!.id
  done.value = true
  save(yes ? { audioStudios: [...s.value.audioStudios, id] } : { dubsDeclined: [...s.value.dubsDeclined ?? [], id] })
}
</script>

<template>
  <button type="button" class="chip" :class="{ 'has-dot': often }" aria-haspopup="dialog" @click="show">{{ $t('dubs.title') }}</button>
  <Modal v-model:open="open" :title="$t('settings.studios')">
    <div v-if="often" class="dubask" role="group" :aria-label="$t('dubs.title')">
      <p>{{ $t('dubs.ask', { studio: often.name }) }}</p>
      <button type="button" class="btn btn--ghost btn--sm" @click="answer(true)">{{ $t('dubs.yes') }}</button>
      <button type="button" class="btn btn--text btn--sm" @click="answer(false)">{{ $t('dubs.no') }}</button>
    </div>
    <p v-else class="sect__lead">{{ $t('dubs.note') }}</p>
    <OrderList v-if="all?.length" v-model="studios" :label="$t('settings.studios')" :add="$t('settings.addStudio')" :options="all.map(x => ({ value: x.id, label: x.name }))" />
    <p v-else-if="all" class="field__hint">{{ $t('settings.noStudios') }}</p>
  </Modal>
</template>

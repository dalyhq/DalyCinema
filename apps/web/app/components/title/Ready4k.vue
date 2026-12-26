<script setup lang="ts">
import type { UpscaleEstimate, UpscaleNet, UpscaleScope, UpscaleState } from '~/api/types'
import { api } from '~/api/client'
// Готовый 4K: сервер делает улучшенную версию заранее. Долго и много места — поэтому сначала оценка, потом кнопка
const props = defineProps<{ scope: UpscaleScope, name: string }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ changed: [] }>()
const { t } = useI18n()
const fmt = useFmt()
const { busy, act } = useAct()
const level = ref<'fine' | 'max'>('fine')
const clean = ref(false)
const net = computed<UpscaleNet>(() => (clean.value ? `${level.value}-clean` : level.value))
const { data, error, reload } = useLoad(async s => (open.value ? await api.get<UpscaleState>('/admin/upscale', { ...props.scope }, s) : null), [open, () => props.scope])
const { data: cost, error: noCost, pending } = useLoad(async s => (open.value && data.value?.todo ? await api.get<UpscaleEstimate>('/admin/upscale/estimate', { ...props.scope, net: net.value }, s) : null), [open, net, () => data.value?.todo])
const video = (n: number) => t('n.videos', n)
const start = () => act(async () => { data.value = await api.post<UpscaleState>('/admin/upscale', { ...props.scope, net: net.value }) }, t('ready4k.started')).then((ok) => { if (ok) open.value = false })
const stop = () => act(async () => { data.value = await api.del<UpscaleState>('/admin/upscale', { ...props.scope }) })
const asking = ref(false)
const remove = () => act(async () => { data.value = await api.del<UpscaleState>('/admin/upscale/ready', { ...props.scope }) }).then((ok) => { asking.value = false; if (ok) emit('changed') })
watch(open, () => { asking.value = false })
</script>

<template>
  <Modal v-model:open="open" :title="$t('ready4k.title')">
    <p class="field__hint mb-4">{{ name }}</p>
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <div v-else-if="!data" class="grid gap-3"><div class="sk h-8 w-1/2" /><div class="sk h-16" /></div>
    <template v-else>
      <p v-if="data.reason" class="state__text">{{ data.reason }}</p>
      <div v-if="data.queued || data.ready" class="lines" :class="{ 'mb-6': data.todo }">
        <div v-if="data.queued" class="line line--slim"><span class="line__main"><span class="line__name">{{ $t('ready4k.queued', { n: video(data.queued) }) }}</span></span><button type="button" class="btn btn--text" :disabled="busy" @click="stop">{{ $t('act.cancel') }}</button></div>
        <div v-if="data.ready" class="line line--slim"><span class="line__main"><span class="line__name">{{ asking ? $t('ready4k.sure') : $t('ready4k.ready', { n: video(data.ready) }) }}</span><span class="line__meta">{{ asking ? $t('ready4k.sureNote') : fmt.size(data.readyBytes) }}</span></span><button v-if="asking" type="button" class="btn btn--text" @click="asking = false">{{ $t('act.cancel') }}</button><button type="button" class="btn btn--text" :class="{ 'text-danger!': asking }" :disabled="busy" @click="asking ? remove() : asking = true">{{ $t('act.delete') }}</button></div>
      </div>
      <template v-if="data.todo">
        <p class="state__text">{{ $t('ready4k.note') }}</p>
        <div class="mt-5">
          <div class="set"><span class="set__main"><span class="set__name">{{ $t('ready4k.level') }}</span></span><div class="seg -mx-2.5" role="radiogroup" :aria-label="$t('ready4k.level')"><button v-for="l in (['fine', 'max'] as const)" :key="l" type="button" role="radio" :aria-checked="level === l" @click="level = l">{{ $t(`ready4k.${l}`) }}</button></div></div>
          <div class="set"><span class="set__main"><span class="set__name">{{ $t('ready4k.clean') }}</span><span class="set__note">{{ $t('ready4k.cleanNote') }}</span></span><Toggle v-model="clean" :label="$t('ready4k.clean')" /></div>
        </div>
        <div class="mt-5 grid gap-1" role="status">
          <p v-if="pending || (!cost && !noCost)" class="field__hint">{{ $t('ready4k.counting') }}</p>
          <template v-else-if="cost">
            <p class="set__name"><Dots :parts="[video(data.todo), cost.ms != null && $t('ready4k.about', { time: fmt.runtime(Math.max(60_000, cost.ms)) }), $t('ready4k.about', { time: fmt.size(cost.sizeBytes) })]" /></p>
            <p class="field__hint" :class="{ 'text-danger!': !cost.enough }"><Dots :parts="[cost.ms == null && $t('ready4k.later'), cost.freeBytes != null && $t(cost.enough ? 'ready4k.free' : 'ready4k.full', { size: fmt.size(cost.freeBytes) })]" /></p>
          </template>
        </div>
        <div class="form__actions mt-6"><button type="button" class="btn btn--play" :disabled="busy || cost?.enough === false" @click="start">{{ $t('ready4k.act') }}</button></div>
      </template>
    </template>
  </Modal>
</template>

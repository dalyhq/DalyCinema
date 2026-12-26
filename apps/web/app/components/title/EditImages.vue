<script setup lang="ts">
import type { ImageKind, ImageOffer, TitleEdit } from '~/api/types'
import { api } from '~/api/client'
// Постер, фон, логотип: предложенное источниками или свой файл. Меняется сразу
const props = defineProps<{ id: string, edit: TitleEdit }>()
const emit = defineEmits<{ changed: [e: TitleEdit] }>()
const { t } = useI18n()
const fmt = useFmt()
const { busy, act } = useAct()
const kind = ref<ImageKind>('poster')
const KINDS: ImageKind[] = ['poster', 'backdrop', 'logo']
const { data, error, pending, reload } = useLoad(s => api.get<ImageOffer[]>(`/admin/titles/${props.id}/images`, { kind: kind.value }, s), [kind])
const now = computed(() => props.edit.images[kind.value])
const locked = computed(() => props.edit.locked.includes(`images.${kind.value}`))
const setting = ref('')
const put = async (fn: () => Promise<TitleEdit | undefined>) => {
  await act(async () => { const e = await fn() ?? await api.get<TitleEdit>(`/admin/titles/${props.id}/edit`); emit('changed', e) }, t('edit.imageSaved'))
  setting.value = ''
}
const path = () => `/admin/titles/${props.id}/images/${kind.value}`
const take = (o: ImageOffer) => { setting.value = o.url; put(() => api.put<TitleEdit>(path(), { url: o.url })) }
const back = () => put(() => api.del<TitleEdit>(path()))
const over = ref(false)
function files(list?: FileList | null) {
  over.value = false
  const f = list?.[0]
  if (!f) return
  if (!/^image\/(jpeg|png|webp|avif)$/.test(f.type)) { useUi().toast(t('edit.notImage')); return }
  put(() => api.replace<TitleEdit>(path(), f))
}
</script>

<template>
  <div class="seg mb-4 -ml-3" role="radiogroup" :aria-label="$t('edit.tab.images')"><button v-for="k in KINDS" :key="k" type="button" role="radio" :aria-checked="kind === k" @click="kind = k">{{ $t(`edit.kind.${k}`) }}</button></div>
  <label class="imgnow" :class="[`imgnow--${kind}`, { 'is-over': over }]" @dragover.prevent="over = true" @dragleave="over = false" @drop.prevent="files($event.dataTransfer?.files)">
    <span class="imgnow__pic"><img v-if="now" :src="imgUrl(now, kind === 'poster' ? 342 : 780)" alt=""><Ic v-else n="ph:image" /></span>
    <span class="imgnow__text"><span class="line__name">{{ $t(now ? 'edit.imageNow' : 'edit.imageNone') }}<Ic v-if="locked" n="ph:lock-simple-fill" class="ml-2 text-fg-3" /></span><span class="line__meta">{{ $t('edit.imageOwn') }}</span></span>
    <input type="file" accept="image/jpeg,image/png,image/webp,image/avif" :disabled="busy" :aria-label="$t('edit.imageFile')" @change="files(($event.target as HTMLInputElement).files); ($event.target as HTMLInputElement).value = ''">
  </label>
  <button v-if="locked" type="button" class="btn btn--text -ml-2.5" :disabled="busy" @click="back"><Ic n="ph:arrow-counter-clockwise" />{{ $t('edit.imageBack') }}</button>
  <ErrorBlock v-if="error" :error="error" @retry="reload" />
  <div v-else-if="!data || pending" class="offers" :class="`offers--${kind}`"><div v-for="n in 6" :key="n" class="sk offers__pic" /></div>
  <p v-else-if="!data.length" class="state__text mt-4">{{ $t('edit.imagesNone') }}</p>
  <div v-else class="offers" :class="`offers--${kind}`">
    <button v-for="o in data" :key="o.url" type="button" class="offer" :disabled="busy" :aria-pressed="o.url === now" :aria-label="$t('edit.imageTake', { size: `${o.width}×${o.height}`, from: o.source })" @click="take(o)">
      <span class="offers__pic"><FadeImg :src="imgUrl(o.url, kind === 'poster' ? 342 : 500)" loading="lazy" /><Ic v-if="setting === o.url" n="ph:circle-notch" class="spin offer__ic" /><Ic v-else-if="o.url === now" n="ph:check-circle-fill" class="offer__ic" /></span>
      <span class="line__meta"><Dots :parts="[`${o.width}×${o.height}`, o.lang && fmt.langOf({ lang: o.lang, langName: o.lang }), o.source]" /></span>
    </button>
  </div>
</template>

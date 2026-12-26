<script setup lang="ts">
import type { Follow, FollowAction, FollowMode, QualityProfile, Season, TitleCard } from '~/api/types'
import { api } from '~/api/client'
// За чем следить и что делать с найденным
const props = defineProps<{ title: Pick<TitleCard, 'id' | 'title' | 'kind'>, follow?: Follow | null, seasons?: Season[], current?: number | null }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ saved: [] }>()
const { t } = useI18n()
const fmt = useFmt()
const { busy, save, stop } = useFollow()

const series = computed(() => props.title.kind === 'series')
const mode = ref<FollowMode>('all')
const action = ref<FollowAction>('download')
const season = ref('')
const profile = ref('')
const profiles = shallowRef<QualityProfile[]>([])
watch(open, async (o) => {
  if (!o) return
  const f = props.follow
  mode.value = f?.mode ?? 'all'
  action.value = f?.action ?? 'download'
  season.value = String(f?.season ?? props.current ?? props.seasons?.at(-1)?.number ?? '')
  profile.value = f?.profileId ?? ''
  // Профили видит только админ; загрузчику достаётся обычный
  profiles.value = await api.get<QualityProfile[]>('/admin/profiles').catch(() => [])
}, { immediate: true })
const modes = computed(() => (['all', 'future', 'missing', ...(props.seasons?.length ? ['season' as const] : [])] as FollowMode[]).map(id => ({ id, name: t(`follow.mode.${id}`), meta: [t(`follow.modeNote.${id}`)] })))
const actions = computed(() => (['download', 'watch'] as const).map(id => ({ id, name: t(`follow.action.${id}`), meta: [t(`follow.actionNote.${id}`)] })))
/** Сезоны из заявок: сохранение оставит один выбранный */
const others = computed(() => (props.follow?.seasons ?? []).filter(n => n !== Number(season.value)))
const usual = computed(() => profiles.value.find(p => p.isDefault))
async function submit() {
  const one = series.value && mode.value === 'season'
  if (await save(props.title.id, { mode: series.value ? mode.value : 'all', season: one ? Number(season.value) : undefined, action: action.value, profileId: profile.value || undefined })) { open.value = false; emit('saved') }
}
async function off() { if (await stop(props.title.id)) { open.value = false; emit('saved') } }
</script>

<template>
  <Modal v-model:open="open" :title="$t('follow.title', { title: props.title.title })">
    <form class="form" @submit.prevent="submit">
      <div v-if="series"><p class="field__label mb-1.5">{{ $t('follow.what') }}</p>
        <OptList v-model="mode" :label="$t('follow.what')" :options="modes" />
        <Pick v-if="mode === 'season' && seasons" v-model="season" class="mt-3" :label="$t('title.season')" :options="seasons.map(s => ({ value: String(s.number), label: fmt.seasonName(s.number, s.name) }))" /><p v-if="mode === 'season' && others.length" class="field__hint mt-2">{{ $t('follow.others', { list: ranges(others) }) }}</p></div>
      <div><p class="field__label mb-1.5">{{ $t('follow.how') }}</p><OptList v-model="action" :label="$t('follow.how')" :options="actions" /></div>
      <div v-if="profiles.length > 1" class="field"><span class="field__label">{{ $t('follow.profile') }}</span><Pick v-model="profile" wide :label="$t('follow.profile')" :options="[{ value: '', label: usual ? $t('follow.usual', { name: usual.name }) : $t('sort.default') }, ...profiles.filter(p => !p.isDefault).map(p => ({ value: p.id, label: p.name }))]" /></div>
      <div class="form__actions"><button class="btn btn--play" :disabled="busy">{{ $t(follow ? 'act.save' : 'follow.act') }}</button><button v-if="follow" type="button" class="btn btn--text" :disabled="busy" @click="off">{{ $t('follow.stop') }}</button></div>
    </form>
  </Modal>
</template>

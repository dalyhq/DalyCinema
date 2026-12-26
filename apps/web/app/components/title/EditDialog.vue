<script setup lang="ts">
import type { MetadataHit, TitleDetail, TitleEdit } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// «Изменить»: все поля, картинки, люди и «это другой тайтл». Замок держит правку при обновлении из базы
const props = defineProps<{ t: TitleDetail }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ saved: [] }>()
const { t: tr } = useI18n()
const { busy, act } = useAct()
type Field = Exclude<keyof TitleEdit, 'images' | 'locked'>
const LISTS = ['genres', 'tags', 'studios', 'countries'] as const
const FIELDS: Field[] = ['title', 'originalTitle', 'nativeTitle', 'sortTitle', 'tagline', 'overview', 'year', 'endYear', 'releaseDate', 'rating', 'ageRating', 'status', ...LISTS, 'anime', 'people', 'externalIds']
/** Это умел и прежний сервер */
const OLD: Field[] = ['title', 'originalTitle', 'overview', 'year', 'ageRating', 'genres', 'anime']
const tab = ref<'fields' | 'images' | 'people' | 'match'>('fields')
const plain = ref(false)
const tabs = computed(() => (plain.value ? ['fields', 'match'] as const : ['fields', 'images', 'people', 'match'] as const))
const was = shallowRef<TitleEdit | null>(null)
const form = ref<TitleEdit | null>(null)
const want = ref<Partial<Record<Field, boolean>>>({})
const error = ref<unknown>(null)
function take(e: TitleEdit) { was.value = e; form.value = JSON.parse(JSON.stringify(e)) as TitleEdit; want.value = {} }
async function load() {
  error.value = null
  const d = props.t
  try { take(await api.get<TitleEdit>(`/admin/titles/${d.id}/edit`)); plain.value = false }
  catch (e) {
    if (!(e instanceof ApiFailure) || e.status !== 404) { error.value = e; return }
    plain.value = true
    take({ title: d.title, originalTitle: d.originalTitle ?? null, nativeTitle: d.nativeTitle ?? null, sortTitle: null, tagline: d.tagline ?? null, overview: d.overview ?? null, year: d.year ?? null, endYear: d.endYear ?? null, releaseDate: null, rating: d.rating ?? null, ageRating: d.ageRating ?? null, status: d.status ?? null, genres: d.genres, tags: [], studios: d.studios, countries: d.countries, anime: d.anime, people: [], externalIds: {}, images: { poster: null, backdrop: null, logo: null }, locked: [] })
  }
}
watch(open, (o) => { if (o) { form.value = null; load() } }, { immediate: true })

/** Пустое поле — это «нет значения», а не пустая строка */
const clean = (k: Field) => { const v = form.value![k]; return v === '' ? null : k === 'people' ? form.value!.people.filter(p => p.name.trim()) : k === 'externalIds' ? Object.fromEntries(Object.entries(form.value!.externalIds).filter(([, x]) => x.trim())) : v }
const changed = (k: Field) => JSON.stringify(clean(k)) !== JSON.stringify(was.value![k])
const kept = (k: Field) => was.value!.locked.includes(k)
const on = (k: Field) => want.value[k] ?? (changed(k) || kept(k))
const lock = (k: Field) => ({ on: on(k), plain: plain.value, from: props.t.sources?.[k], onToggle: () => { want.value = { ...want.value, [k]: !on(k) } } })
const patch = computed(() => {
  if (!form.value || !was.value) return null
  const list = plain.value ? OLD : FIELDS
  const body = Object.fromEntries(list.filter(k => changed(k) || (on(k) && !kept(k))).map(k => [k, clean(k)]))
  const unlock = plain.value ? [] : list.filter(k => !on(k) && (kept(k) || changed(k)))
  return Object.keys(body).length || unlock.length ? { ...body, ...(unlock.length && { unlock }) } : null
})
async function save() {
  if (!patch.value || !form.value?.title.trim()) return
  if (await act(() => api.patch(`/admin/titles/${props.t.id}`, patch.value), tr('admin.saved'))) { open.value = false; emit('saved') }
}
const run = async (fn: () => Promise<unknown>, done: string) => { if (await act(fn, done)) { open.value = false; emit('saved') } }
const identify = (h: MetadataHit) => run(() => api.post(`/admin/titles/${props.t.id}/identify`, h), tr('admin.identifying', { title: h.title }))
const refresh = () => run(() => api.post(`/admin/titles/${props.t.id}/refresh`), tr('admin.refreshing'))
const removing = ref(false)
async function remove() { if (await act(() => api.del(`/admin/titles/${props.t.id}`), tr('admin.titleRemoved', { title: props.t.title }))) { removing.value = false; open.value = false; await navigateTo('/') } }
const leaving = ref(false)
/** Закрыть с правками — спросить: их набирали руками */
const shown = computed({ get: () => open.value, set: (o) => { if (!o && patch.value && !busy.value) leaving.value = true; else open.value = o } })
const facets = computed(() => props.t)
/** Сервер хранит занятие русским словом */
const JOBS = computed(() => [['Актёр', tr('edit.job.actor')], ['Режиссёр', tr('edit.job.director')], ['Сценарист', tr('edit.job.writer')], ['Оператор', tr('edit.job.camera')], ['Композитор', tr('edit.job.composer')], ['Создатель', tr('edit.job.creator')]] as const)
const IDS = [['tmdb', 'TMDB'], ['imdb', 'IMDb'], ['anilist', 'AniList'], ['tvmaze', 'TVmaze']] as const
const num = (k: 'year' | 'endYear' | 'rating', e: Event) => { const v = (e.target as HTMLInputElement).value.replace(',', '.'); form.value![k] = v.trim() && Number.isFinite(Number(v)) ? Number(v) : null }
</script>

<template>
  <Drawer v-model:open="shown" wide :title="$t('edit.title')">
    <div class="tabs tabs--drawer" role="tablist"><button v-for="x in tabs" :key="x" type="button" class="tab" role="tab" :aria-selected="tab === x" @click="tab = x">{{ $t(`edit.tab.${x}`) }}</button></div>
    <ErrorBlock v-if="error" :error="error" @retry="load" />
    <div v-else-if="!form" class="form"><div v-for="n in 6" :key="n" class="sk h-12" /></div>
    <form v-else-if="tab === 'fields'" id="edit-form" class="form" @submit.prevent="save">
      <p v-if="!plain" class="field__hint">{{ $t('edit.lockNote') }}</p>
      <LockField v-slot="{ id }" :label="$t('admin.f.title')" v-bind="lock('title')"><input :id="id" v-model="form.title" class="input" required></LockField>
      <div class="form__row">
        <LockField v-slot="{ id }" :label="$t('admin.f.original')" v-bind="lock('originalTitle')"><input :id="id" v-model="form.originalTitle" class="input"></LockField>
        <LockField v-if="!plain" v-slot="{ id }" :label="$t('edit.f.native')" v-bind="lock('nativeTitle')"><input :id="id" v-model="form.nativeTitle" class="input"></LockField>
      </div>
      <template v-if="!plain">
        <LockField v-slot="{ id }" :label="$t('edit.f.sort')" v-bind="lock('sortTitle')"><input :id="id" v-model="form.sortTitle" class="input" :placeholder="form.title"></LockField>
        <LockField v-slot="{ id }" :label="$t('edit.f.tagline')" v-bind="lock('tagline')"><input :id="id" v-model="form.tagline" class="input"></LockField>
      </template>
      <LockField v-slot="{ id }" :label="$t('admin.f.overview')" v-bind="lock('overview')"><textarea :id="id" v-model="form.overview" class="input" rows="5" /></LockField>
      <div class="form__row form__row--3 max-[699px]:grid-cols-2!">
        <LockField v-slot="{ id }" :label="$t('admin.f.year')" v-bind="lock('year')"><input :id="id" class="input" inputmode="numeric" maxlength="4" :value="form.year ?? ''" @change="num('year', $event)"></LockField>
        <LockField v-if="t.kind === 'series' && !plain" v-slot="{ id }" :label="$t('edit.f.endYear')" v-bind="lock('endYear')"><input :id="id" class="input" inputmode="numeric" maxlength="4" :value="form.endYear ?? ''" @change="num('endYear', $event)"></LockField>
        <LockField v-if="!plain" v-slot="{ id }" :label="$t('edit.f.release')" v-bind="lock('releaseDate')"><input :id="id" v-model="form.releaseDate" class="input" type="date"></LockField>
        <LockField v-if="!plain" v-slot="{ id }" :label="$t('edit.f.rating')" v-bind="lock('rating')"><input :id="id" class="input" inputmode="decimal" :value="form.rating ?? ''" @change="num('rating', $event)"></LockField>
        <LockField v-slot="{ id }" :label="$t('admin.f.age')" v-bind="lock('ageRating')"><input :id="id" v-model="form.ageRating" class="input" placeholder="16+"></LockField>
      </div>
      <LockField v-if="t.kind === 'series' && !plain" :label="$t('edit.f.status')" v-bind="lock('status')"><div class="chips" role="radiogroup" :aria-label="$t('edit.f.status')"><button v-for="x in (['continuing', 'ended'] as const)" :key="x" type="button" role="radio" class="chip" :aria-checked="form.status === x" @click="form.status = x">{{ $t(`cat.status.${x}`) }}</button></div></LockField>
      <LockField v-slot="{ id }" :label="$t('admin.f.genres')" v-bind="lock('genres')"><TagInput :id="id" v-model="form.genres" :label="$t('admin.f.genres')" :hints="facets.genres" /></LockField>
      <template v-if="!plain">
        <LockField v-slot="{ id }" :label="$t('cat.f.tags')" v-bind="lock('tags')"><TagInput :id="id" v-model="form.tags" :label="$t('cat.f.tags')" /></LockField>
        <LockField v-slot="{ id }" :label="$t('cat.f.studios')" v-bind="lock('studios')"><TagInput :id="id" v-model="form.studios" :label="$t('cat.f.studios')" /></LockField>
        <LockField v-slot="{ id }" :label="$t('cat.f.countries')" v-bind="lock('countries')"><TagInput :id="id" v-model="form.countries" :label="$t('cat.f.countries')" /></LockField>
      </template>
      <div class="set"><span class="set__main"><span class="set__name">{{ $t('admin.f.anime') }}</span><span class="set__note">{{ $t('admin.f.animeNote') }}</span></span><Toggle v-model="form.anime" :label="$t('admin.f.anime')" /></div>
      <LockField v-if="!plain" :label="$t('title.links')" v-bind="lock('externalIds')"><div class="form__row"><label v-for="[k, n] in IDS" :key="k" class="idfield"><span>{{ n }}</span><input v-model="form.externalIds[k]" class="input input--sm" :aria-label="n"></label></div></LockField>
    </form>
    <EditImages v-else-if="tab === 'images'" :id="t.id" :edit="was!" @changed="was = { ...was!, images: $event.images, locked: $event.locked }; $emit('saved')" />
    <form v-else-if="tab === 'people'" id="edit-form" class="form" @submit.prevent="save">
      <LockField :label="$t('title.people')" v-bind="lock('people')">
        <div v-for="(p, i) in form.people" :key="i" class="whorow">
          <input v-model="p.name" class="input input--sm" :placeholder="$t('edit.f.name')" :aria-label="$t('edit.f.name')">
          <Pick v-model="p.job" :label="$t('edit.f.job')" :options="[...JOBS.map(([value, label]) => ({ value, label })), ...(JOBS.some(j => j[0] === p.job) ? [] : [{ value: p.job, label: p.job }])]" />
          <input v-model="p.role" class="input input--sm" :placeholder="$t('edit.f.role')" :aria-label="$t('edit.f.role')">
          <button type="button" class="icon-btn icon-btn--sm" :aria-label="$t('settings.remove', { name: p.name || i + 1 })" @click="form.people = form.people.filter((_, n) => n !== i)"><Ic n="ph:x" /></button>
        </div>
        <button type="button" class="btn btn--text -ml-2.5 mt-2 justify-self-start" @click="form.people = [...form.people, { name: '', job: 'Актёр', role: null }]"><Ic n="ph:plus" />{{ $t('edit.personAdd') }}</button>
      </LockField>
    </form>
    <template v-else>
      <p class="field__hint mb-4">{{ $t('edit.matchNote') }}</p>
      <MetaSearch :q="t.originalTitle || t.title" :kind="t.kind" :year="t.year" :anime="t.anime" @pick="identify" />
      <div class="form__actions mt-6 border-t border-hair pt-4"><button type="button" class="btn btn--text" :disabled="busy" @click="refresh"><Ic n="ph:arrow-clockwise" />{{ $t('admin.refresh') }}</button><button type="button" class="btn btn--text text-danger!" :disabled="busy" @click="removing = true"><Ic n="ph:trash" />{{ $t('admin.removeTitle') }}</button></div>
    </template>
    <template v-if="form && (tab === 'fields' || tab === 'people')" #foot><button class="btn btn--play" form="edit-form" :disabled="busy || !patch">{{ $t('act.save') }}</button><button type="button" class="btn btn--text" @click="shown = false">{{ $t('act.cancel') }}</button></template>
  </Drawer>
  <Confirm v-model:open="removing" :title="$t('admin.removeTitleQ', { title: t.title })" :text="$t('admin.removeTitleText')" :action="$t('admin.removeTitle')" :busy="busy" @confirm="remove" />
  <Confirm v-model:open="leaving" :title="$t('edit.leaveQ')" :text="$t('edit.leaveText')" :action="$t('edit.leave')" @confirm="leaving = false; open = false" />
</template>

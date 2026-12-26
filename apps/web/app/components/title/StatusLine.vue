<script setup lang="ts">
import type { TitleDetail } from '~/api/types'
// Заявка ждёт решения — она под кнопками; чего не хватает и когда искали — над сериями
const props = defineProps<{ title: TitleDetail, part: 'ask' | 'follow' | 'all' }>()
const emit = defineEmits<{ edit: [], ask: [], changed: [] }>()
const { t } = useI18n()
const inbox = useInbox()
const fmt = useFmt()
const auth = useAuth()
const { busy, search, cancel, approve, decline } = useFollow()
const f = computed(() => (auth.canDownload ? props.title.follow : null))
/** Когда всё на месте, говорить не о чем: слежение видно под «Ещё» */
const lacking = computed(() => (props.part !== 'ask' && f.value?.missing ? f.value : null))
const asks = computed(() => props.part !== 'follow')
const got = computed(() => props.title.kind === 'movie' && props.title.available)
const r = computed(() => (!got.value && props.title.request && props.title.request.state !== 'available' ? props.title.request : null))
/** Чужая заявка, которую можно решить прямо здесь */
const theirs = computed(() => (auth.canApprove && r.value?.state === 'pending' ? r.value : null))
const mine = computed(() => (!f.value && !theirs.value ? r.value : null))
async function decide(ok: Promise<boolean>) { if (await ok) { emit('changed'); inbox.refresh() } }
const searching = ref(false)
async function now() { searching.value = true; if (await search(props.title.id)) emit('changed'); searching.value = false }
const lacks = computed(() => (props.title.kind === 'movie' ? t('follow.noFilm') : t('n.lacking', f.value?.missing ?? 0)))
const looked = computed(() => (searching.value ? t('follow.searching') : f.value?.checkedAt ? t('follow.looked', { ago: fmt.ago(f.value.checkedAt) }) : t('follow.soon')))
const seasonList = (n?: number[] | null) => (n?.length ? t('request.some', { list: ranges(n) }) : '')
</script>

<template>
  <div v-if="lacking" class="status" role="status">
    <button type="button" class="status__text" :title="lacking.lastResult ?? undefined" @click="$emit('edit')"><span><Dots :parts="[lacking.mode === 'season' && seasonList(lacking.seasons), lacks, !got && looked]" /></span></button>
    <button type="button" class="btn btn--text" :disabled="busy" @click="now">{{ $t('follow.search') }}</button>
  </div>
  <div v-if="asks && theirs" class="status" role="status">
    <p class="status__text"><span><Dots :parts="[$t('request.asks', { name: theirs.user.name }), seasonList(theirs.seasons), theirs.note && `«${theirs.note}»`]" /></span></p>
    <button type="button" class="btn btn--text" :disabled="busy" @click="decide(approve(theirs))">{{ $t('request.approve') }}</button><button type="button" class="btn btn--text" :disabled="busy" @click="decide(decline(theirs))">{{ $t('request.decline') }}</button>
  </div>
  <div v-if="asks && mine" class="status" role="status">
    <p class="status__text"><span><Dots :parts="[$t(mine.state === 'approved' && !auth.downloadsOn ? 'request.agreed' : `request.mine.${mine.state}`), seasonList(mine.seasons), mine.state === 'declined' ? mine.reason : null]" /></span></p>
    <button v-if="mine.state === 'pending'" type="button" class="btn btn--text" :disabled="busy" @click="cancel(mine).then(ok => ok && emit('changed'))">{{ $t('request.cancel') }}</button>
    <button v-else-if="mine.state === 'declined'" type="button" class="btn btn--text" @click="$emit('ask')">{{ $t('request.again') }}</button>
  </div>
</template>

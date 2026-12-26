<script setup lang="ts">
import type { PluginPage } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// Страница плагина: у администратора — внутри карточки, у зрителя — по адресу /plugin/<id>
const props = defineProps<{ id: string }>()
const emit = defineEmits<{ title: [string] }>()
const ui = useUi()
const fmt = useFmt()
const { busy, act } = useAct()
interface Place { path: string, q?: string, page?: number }
const route = useRoute()
const trail = ref<Place[]>([{ path: String(route.query.path ?? '') }])
const now = computed(() => trail.value.at(-1)!)
const key = computed(() => pagePlace(props.id, now.value))
const { data, error, pending, reload } = useLoad(async (s) => {
  const [place, at] = [now.value, key.value]
  // Открывали раньше — показываем сразу, а свежее едет следом
  const known = PAGES.get(at)
  if (known) data.value = known
  const fresh = await api.get<PluginPage>(`/plugins/${props.id}/page`, { ...place }, s)
  PAGES.set(at, fresh)
  return fresh
}, [key])
const step = (p: Place) => { trail.value = [...trail.value, p] }
/** Вкладка, поиск и листание — та же страница: «Назад» ведёт мимо них */
const turn = (p: Place) => { trail.value = [...trail.value.slice(0, -1), p] }
/** После отправки формы плагин отвечает уже новой страницей */
const send = (to: string, form: Record<string, unknown>) => act(async () => {
  const next = await api.post<PluginPage>(`/plugins/${props.id}/page`, { path: to, form })
  if (next) data.value = next
  if (next?.message) ui.toast(next.message)
})
// Обновляется сама, пока на неё смотрят и ничего в ней не пишут
const seen = useDocumentVisibility()
let timer: ReturnType<typeof setTimeout> | undefined
watch([data, pending], () => {
  clearTimeout(timer)
  const every = data.value?.refreshMs
  if (!every || pending.value) return
  const again = () => { if (seen.value === 'visible' && !busy.value && !document.activeElement?.closest('.pblocks form')) reload(); else timer = setTimeout(again, 1000) }
  timer = setTimeout(again, Math.max(5000, every))
})
onScopeDispose(() => clearTimeout(timer))
const account = computed(() => error.value instanceof ApiFailure && ['plugin_account', 'plugin_login'].includes(error.value.code))
watch(data, (d) => { if (d) emit('title', d.title) })
</script>

<template>
  <div>
    <button v-if="trail.length > 1" type="button" class="btn btn--text -ml-3 mb-3" @click="trail = trail.slice(0, -1)"><Ic n="ph:arrow-left" /><span>{{ $t('act.back') }}</span></button>
    <StateBlock v-if="account" icon="ph:sign-in" :title="$t('acct.needed')" :text="fmt.error(error)"><NuxtLink class="btn btn--play" to="/settings/plugins">{{ $t('acct.toMine') }}</NuxtLink></StateBlock>
    <ErrorBlock v-else-if="error && !data" :error="error" @retry="reload" />
    <p v-else-if="!data && pending" class="line__meta flex items-center gap-2" role="status"><Ic n="ph:circle-notch" class="spin" />{{ $t('plg.pageLoading') }}</p>
    <PluginBlocks v-else-if="data" :key="now.path" :blocks="data.blocks" :busy="busy" @go="path => step({ path })" @turn="turn" @send="send" />
  </div>
</template>

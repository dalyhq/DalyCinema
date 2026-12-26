<script setup lang="ts">
import type { FoundSubtitle, SubtitleTrack } from '~/api/types'
import type { Player } from '~/composables/usePlayer'
import { api } from '~/api/client'
// Субтитры из плагинов: найденное подключается так же, как свой файл
const props = defineProps<{ p: Player }>()
const emit = defineEmits<{ done: [] }>()
const { t, locale } = useI18n()
const fmt = useFmt()
const auth = useAuth()
const { busy, act } = useAct()
const version = props.p.session.value!.version.id
const langs = [...new Set([auth.me?.settings.subtitleLang, locale.value, 'ru', 'uk', 'en'].filter((x): x is string => !!x))]
const lang = ref(langs[0]!)
const { data, error, pending, reload } = useLoad(s => api.get<FoundSubtitle[]>(`/versions/${version}/subtitles/find`, { lang: lang.value }, s), [lang])
const taking = ref('')
const keyOf = (f: FoundSubtitle) => `${f.pluginId} ${f.id}`
async function take(f: FoundSubtitle) {
  taking.value = keyOf(f)
  const ok = await act(async () => {
    const made = await api.post<SubtitleTrack>(`/versions/${version}/subtitles/take`, { pluginId: f.pluginId, id: f.id })
    await props.p.reopen({ subtitleTrackId: made.id })
  }, t('subs.added'))
  taking.value = ''
  if (ok) emit('done')
}
const names = computed(() => new Intl.DisplayNames([locale.value], { type: 'language' }))
/** Код языка пришёл от плагина: может оказаться чем угодно */
const nameOf = (code: string) => { try { return names.value.of(code) ?? code } catch { return code } }
</script>

<template>
  <div class="findsubs">
    <div class="chips" role="radiogroup" :aria-label="$t('subs.lang')"><button v-for="l in langs" :key="l" type="button" class="chip" role="radio" :aria-checked="lang === l" @click="lang = l">{{ nameOf(l) }}</button></div>
    <p v-if="pending" class="findsubs__say" role="status"><Ic n="ph:circle-notch" class="spin" />{{ $t('admin.searching') }}</p>
    <p v-else-if="error" class="findsubs__say" role="alert">{{ fmt.error(error) }} <button type="button" class="btn btn--text" @click="reload">{{ $t('act.retry') }}</button></p>
    <p v-else-if="!data?.length" class="findsubs__say" role="status">{{ $t('subs.none') }}</p>
    <ul v-else class="findsubs__list"><li v-for="f in data" :key="keyOf(f)"><button type="button" :disabled="busy" @click="take(f)"><PluginIcon :icon="f.icon ?? null" ability="subtitles" :size="32" /><span class="min-w-0"><span class="findsubs__name">{{ f.name }}</span><span class="findsubs__meta"><Dots :parts="[f.lang !== lang && nameOf(f.lang), f.note, f.plugin]" /></span></span><Ic v-if="taking === keyOf(f)" n="ph:circle-notch" class="spin" /></button></li></ul>
  </div>
</template>

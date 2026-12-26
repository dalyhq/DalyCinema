import type { AudioTrack, PlayTarget, SubtitleTrack, TitleCard } from '~/api/types'
import { ApiFailure } from '~/api/client'

/** Подписи, которым нужен словарь */
export function useFmt() {
  const { t, locale } = useI18n()
  const auth = useAuth()
  const runtime = (ms?: number | null) => {
    if (!ms) return ''
    const { h, m } = runtimeParts(ms)
    return h ? (m ? t('fmt.hm', { h, m }) : t('fmt.h', { h })) : t('fmt.m', { m: Math.max(1, m) })
  }
  const left = (target: Pick<PlayTarget, 'positionMs' | 'durationMs'>) => t('fmt.left', { time: runtime(Math.max(60_000, target.durationMs - target.positionMs)) })
  const rating = (r: number) => decimal(r, locale.value)
  const kind = (c: Pick<TitleCard, 'kind' | 'anime'>) => (c.anime ? t(c.kind === 'movie' ? 'kind.animeMovie' : 'kind.anime') : t(`kind.${c.kind}`))
  const seasonEp = (season?: number | null, ep?: number | null) => (season === 0 ? t('fmt.specialEp', { ep }) : t('fmt.seasonEp', { season, ep }))
  const seasonName = (n: number, name?: string | null) => (n === 0 ? t('fmt.specials') : name && !/^(season|сезон|сезон)\s*\d+$|^\d+\s*сезон$/i.test(name) ? name : t('fmt.season', { n }))
  const dub = (a: AudioTrack) => t(`dub.${a.dubType}`)
  /** Сервер называет языки по-русски; на других языках интерфейса — по коду */
  const langNames = computed(() => new Intl.DisplayNames([locale.value], { type: 'language', fallback: 'none' }))
  const langOf = (x: { lang?: string | null, langName: string }) => {
    let n: string | undefined
    try { n = x.lang && x.lang !== 'und' ? langNames.value.of(x.lang) : undefined } catch { /* код не по стандарту */ }
    return n ? n[0]!.toLocaleUpperCase(locale.value) + n.slice(1) : x.langName
  }
  const langList = (codes: string[]) => codes.map(c => langOf({ lang: c, langName: c })).join(', ')
  /** Внутри фразы: по-английски названия языков остаются с большой буквы */
  const lower = (x: string) => (locale.value === 'en' ? x : x.toLocaleLowerCase(locale.value))
  const audioName = (a: AudioTrack) => {
    const who = a.dubType === 'original' ? t('dub.originalShort') : a.studio ?? a.title
    return who ? `${langOf(a)} · ${who}` : langOf(a)
  }
  const audioShort = (a?: AudioTrack | null) => (!a ? t('tracks.none') : a.dubType === 'original' ? t('tracks.originalLang', { lang: lower(langOf(a)) }) : a.studio ?? langOf(a))
  const audioMeta = (a: AudioTrack) => [a.dubType === 'original' || a.dubType === 'unknown' ? null : dub(a), `${codecName(a.codec)} ${channelsName(a.channels)}`, a.external ? t('tracks.external') : null, a.offsetMs ? t('tracks.offset', { ms: `${a.offsetMs > 0 ? '+' : '−'}${Math.abs(a.offsetMs)}` }) : null].filter(Boolean) as string[]
  const subName = (s: SubtitleTrack) => `${langOf(s)} · ${s.forced ? t('tracks.forced') : s.sdh ? t('tracks.sdh') : s.title || t('tracks.full')}`
  const subShort = (s?: SubtitleTrack | null) => (!s ? t('tracks.off') : s.forced ? t('tracks.forced') : langOf(s))
  const subMeta = (s: SubtitleTrack) => [s.format === 'bitmap' ? t('tracks.bitmap') : s.format.toUpperCase(), s.format === 'ass' ? t('tracks.styled') : null, s.external ? t('tracks.external') : null].filter(Boolean) as string[]
  const date = (iso: string, o: Intl.DateTimeFormatOptions = { day: 'numeric', month: 'long' }) => { const own = auth.me?.settings.dates; return own && own !== 'auto' && o.day ? dateBy(new Date(iso), own, !!o.year) + (o.weekday ? `, ${new Date(iso).toLocaleDateString(locale.value, { weekday: o.weekday })}` : '') : new Date(iso).toLocaleDateString(locale.value, o) }
  function ago(iso?: string | null) {
    if (!iso) return ''
    const min = Math.round((Date.now() - Date.parse(iso)) / 60000)
    if (min < 1) return t('fmt.now')
    const rtf = new Intl.RelativeTimeFormat(locale.value, { numeric: 'auto' })
    return min < 60 ? rtf.format(-min, 'minute') : min < 1440 ? rtf.format(-Math.round(min / 60), 'hour') : min < 43200 ? rtf.format(-Math.round(min / 1440), 'day') : date(iso, { day: 'numeric', month: 'long', year: 'numeric' })
  }
  const size = (n: number) => bytes(n, locale.value)
  const speed = (n: number) => t('fmt.perSec', { v: size(n) })
  const error = (e: unknown) => (e instanceof ApiFailure ? (e.status === 0 ? t('err.offline') : sentence(e.message) || t('err.common')) : t('err.common'))
  return { langList, langOf, lower, runtime, left, rating, kind, seasonEp, seasonName, dub, audioName, audioShort, audioMeta, subName, subShort, subMeta, date, ago, size, speed, error, locale }
}

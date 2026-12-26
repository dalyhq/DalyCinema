import type { MyShow } from '~/api/types'

/** Подпись «Моих сериалов» — одна строка: какая серия и сколько осталось, чего нет на сервере или когда новая */
export function useMyShows() {
  const { t } = useI18n()
  const fmt = useFmt()
  /** «завтра», «29 декабря», а через полгода и дальше — ещё и год */
  function when(date: string) {
    const at = dayDate(date)
    const days = Math.round((at.getTime() - dayDate(dayKey(new Date())).getTime()) / 86_400_000)
    if (days >= 0 && days <= 1) return new Intl.RelativeTimeFormat(fmt.locale.value, { numeric: 'auto' }).format(days, 'day')
    return fmt.date(at.toISOString(), { day: 'numeric', month: 'long', ...(days > 180 && { year: 'numeric' }) })
  }
  function line(s: MyShow): (string | null)[] {
    if (showState(s) === 'wait') return [s.next?.date ? t('mine.airs', { date: when(s.next.date) }) : t('mine.seen')]
    return s.target
      ? [fmt.seasonEp(s.target.season, s.target.episode), fmt.lower(t('mine.left', s.left))]
      : [fmt.seasonEp(s.absent?.season, s.absent?.episode), t('mine.absent')]
  }
  return { line }
}

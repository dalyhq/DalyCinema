/** Часы на всю страницу одни: в расписании до сотни строк */
const useClock = createSharedComposable(() => {
  const now = shallowRef(new Date())
  useIntervalFn(() => { now.value = new Date() }, 30_000)
  return now
})

/** Подписи расписания: время, «через 2 дня», «в среду в 17:30» */
export function useAiring() {
  const { t, locale } = useI18n()
  const fmt = useFmt()
  const now = useClock()
  const time = (iso: string) => new Date(iso).toLocaleTimeString(locale.value, { hour: '2-digit', minute: '2-digit' })
  const aired = (iso: string) => Date.parse(iso) <= now.value.getTime()
  function relative(iso: string) {
    const { n, unit } = timeTo(new Date(iso), now.value)
    return new Intl.RelativeTimeFormat(locale.value, { numeric: unit === 'day' ? 'auto' : 'always' }).format(n, unit)
  }
  /** Когда именно: сегодня хватит времени, на этой неделе — дня недели, дальше нужна дата */
  function exact(iso: string) {
    const at = new Date(iso)
    const days = Math.round((dayDate(dayKey(at)).getTime() - dayDate(dayKey(now.value)).getTime()) / 86_400_000)
    if (days === 0) return t('anime.at', { time: time(iso) })
    return days > 0 && days < 7 ? t(`anime.on.d${at.getDay()}`, { time: time(iso) }) : t('anime.onDate', { date: fmt.date(iso), time: time(iso) })
  }
  return { now, time, aired, relative, exact }
}

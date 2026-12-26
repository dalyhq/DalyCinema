/** Подписи и готовые отрезки, общие для обоих каталогов */
export function useFilters() {
  const { t, locale } = useI18n()
  const now = new Date().getFullYear()
  const decade = Math.floor(now / 10) * 10
  const years = computed(() => [
    { value: '', label: t('filter.anyYear') },
    ...[0, 1, 2].map(n => ({ value: String(now - n), label: String(now - n) })),
    ...[0, 1, 2, 3, 4].map((n) => { const d = decade - n * 10; return { value: `${d}-${d + 9}`, label: t('filter.decade', { d: d < 2000 ? d - 1900 : d }) } }),
    { value: `1900-${decade - 41}`, label: t('filter.older') },
  ])
  /** Годы одним выбором: готовые отрезки и тот, что набрали в панели */
  function useSpan(f: () => { yearFrom: string, yearTo: string }, set: (v: { yearFrom: string, yearTo: string }) => unknown) {
    const span = computed({
      get: () => { const { yearFrom: a, yearTo: b } = f(); return a && a === b ? a : a || b ? `${a}-${b}` : '' },
      set: (v) => { const [a = '', b = a] = v.split('-'); set({ yearFrom: a, yearTo: b }) },
    })
    const spanName = computed(() => { const { yearFrom: a, yearTo: b } = f(); return years.value.find(y => y.value === span.value)?.label ?? (a && b ? `${a}–${b}` : a ? t('cat.since', { y: a }) : t('cat.until', { y: b })) })
    const spans = computed(() => (years.value.some(y => y.value === span.value) ? years.value : [...years.value, { value: span.value, label: spanName.value }]))
    return { span, spanName, spans }
  }
  const lengthName = (from: string, to: string) => (from && to ? t('filt.between', { a: from, b: to }) : from ? t('filt.over', { n: from }) : t('filt.under', { n: to }))
  const names = computed(() => new Intl.DisplayNames([locale.value], { type: 'region', fallback: 'code' }))
  const country = (code: string) => {
    if (code === 'SU') return t('filt.ussr')
    try { return names.value.of(code) ?? code } catch { return code }
  }
  return { years, useSpan, lengthName, country }
}

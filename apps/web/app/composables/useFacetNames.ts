import type { FacetValue } from '~/api/types'

/** Как назвать значение фильтра человеку */
export function useFacetNames() {
  const { t } = useI18n()
  const fmt = useFmt()
  const QUALITY: Record<string, string> = { '4k': '4K', '1080': '1080p', '720': '720p' }
  const name = (k: FilterList, v: string, list: FacetValue[] = []) => {
    const own = list.find(x => x.value === v)?.name
    if (k === 'resolution') return QUALITY[v] ?? t('cat.sd')
    if (k === 'audioLang' || k === 'subLang') return fmt.langOf({ lang: v, langName: own ?? v })
    return own ?? facetName(v)
  }
  const options = (k: FilterList, list: FacetValue[]) => list.map(x => ({ value: x.value, label: name(k, x.value, list), count: x.count }))
  return { name, options }
}

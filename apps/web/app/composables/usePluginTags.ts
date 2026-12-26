/** Разделы каталога: свои переводим, остальные — словами автора */
export function usePluginTags() {
  const { t, te } = useI18n()
  const tagName = (x: string) => { const key = `plg.tag.${x}`; return te(key) ? t(key) : x }
  return { tagName }
}

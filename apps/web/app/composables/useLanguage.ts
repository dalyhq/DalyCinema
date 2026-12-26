const CHOSEN = 'dc_lang_chosen'
const base = (l: string) => l.toLowerCase().split('-')[0]!

/**
 * Каким языком говорить, пока человек не выбрал сам. Названия и описания — на языке сервера, поэтому, если браузер
 * называет этот язык среди знакомых, на нём и весь сайт: иначе кнопки на одном языке, а фильмы на другом.
 */
export function followed(now: string, server: string, knows: readonly string[], all: readonly string[]) {
  const [first] = knows.map(base).filter(l => all.includes(l))
  // Сайт уже не на том языке, который взял бы из браузера сам: значит, его выбрали раньше
  if (now !== (first ?? 'en')) return now
  const s = base(server)
  return all.includes(s) && knows.some(l => base(l) === s) ? s : now
}

export function useLanguage() {
  const i18n = useNuxtApp().$i18n
  type Code = Parameters<typeof i18n.setLocale>[0]
  const all = () => i18n.locales.value.map(l => l.code as string)
  async function choose(code: string) {
    localStorage.setItem(CHOSEN, '1')
    await i18n.setLocale(code as Code)
  }
  async function follow(server: string) {
    if (localStorage.getItem(CHOSEN)) return
    const code = followed(i18n.locale.value, server, navigator.languages, all())
    if (code !== i18n.locale.value) await i18n.setLocale(code as Code)
  }
  return { choose, follow }
}

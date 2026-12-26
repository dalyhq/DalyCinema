/** Страницы, открытые без входа: язык — из адреса, а без него — язык сайта. Чужой выбор языка они не меняют */
export async function useLegal(page: 'privacy' | 'support') {
  const { t, te, locale, locales, loadLocaleMessages } = useI18n()
  const route = useRoute()
  const lang = computed(() => locales.value.find(l => l.code === route.query.lang)?.code ?? locale.value)
  await loadLocaleMessages(lang.value)
  const ready = ref(lang.value)
  watch(lang, async (l) => { await loadLocaleMessages(l); ready.value = l })
  const say = (key: string) => t(key, {}, { locale: ready.value })
  const has = (key: string) => te(key, ready.value)
  useHead({ title: () => say(`legal.${page}.title`), htmlAttrs: { lang: ready } })
  return { lang: ready, langs: locales, say, has }
}

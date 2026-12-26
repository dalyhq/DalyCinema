import { speak } from '~/api/client'

export default defineNuxtPlugin((nuxt) => {
  const locale = (nuxt.$i18n as { locale: Ref<string> }).locale
  // Атрибут ставим через useHead: иначе его перебил бы язык из nuxt.config
  useHead({ htmlAttrs: { lang: locale } })
  watch(locale, speak, { immediate: true, flush: 'sync' })
})

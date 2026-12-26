import { pluralRule } from '../app/utils/format'

// Список приходит из nuxt.config: языки ищет сборка, в браузере папок нет.
// Отдельной строкой: имя с точкой после него сборка страниц не подставляет
declare const __LANGUAGES__: string[]
const known = __LANGUAGES__

export default defineI18nConfig(() => ({
  legacy: false,
  // Чего нет в языке, показывается по-английски; ru, uk и en переведены целиком
  fallbackLocale: 'en',
  pluralRules: Object.fromEntries(known.map(l => [l, pluralRule(l)])),
}))

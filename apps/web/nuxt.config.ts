import tailwindcss from '@tailwindcss/vite'
import { languages } from './i18n/languages.mjs'
import { version } from './version.mjs'

// i18n.config.ts читают и браузер, и сборка страниц
const known = { __LANGUAGES__: JSON.stringify(languages().map(l => l.code)) }

const devApi = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env.DALYCINEMA_DEV_API ?? 'http://localhost:8500'

// Один SPA: собранную статику отдаёт сервер, иконки, шрифты и WASM лежат внутри сборки
export default defineNuxtConfig({
  compatibilityDate: '2026-11-01',
  ssr: false,
  devtools: { enabled: false },
  modules: ['@pinia/nuxt', '@nuxtjs/i18n', '@nuxt/icon', '@nuxt/eslint', '@vueuse/nuxt'],
  css: ['~/assets/css/main.css'],
  components: [{ path: '~/components', pathPrefix: false }],

  app: {
    head: {
      htmlAttrs: { lang: 'ru' },
      title: 'DalyCinema',
      meta: [
        { name: 'viewport', content: 'width=device-width, initial-scale=1, viewport-fit=cover' },
        { name: 'color-scheme', content: 'dark' },
        { name: 'theme-color', content: '#000000' },
        { name: 'robots', content: 'noindex' },
      ],
      link: [
        { rel: 'icon', sizes: '32x32', href: '/favicon.ico' },
        { rel: 'icon', type: 'image/svg+xml', href: '/favicon.svg' },
        { rel: 'apple-touch-icon', href: '/apple-touch-icon.png' },
        { rel: 'manifest', href: '/manifest.webmanifest' },
      ],
    },
  },

  devServer: { port: 3500 },
  nitro: { replace: known, devProxy: { '/api': { target: `${devApi}/api`, ws: true } }, compressPublicAssets: { gzip: true, brotli: true } },
  // Страницы одинаково пусты до запуска: хватает 200.html, а папка на каждый адрес добавляла бы перенаправление на «/адрес/»
  hooks: { 'prerender:routes': ({ routes }) => { for (const r of routes) if (r !== '/' && !r.endsWith('.html')) routes.delete(r) } },
  // Ролик и кадры для моков — только в разработке, в сборку не попадают
  $development: { nitro: { publicAssets: [{ dir: new URL('./mock-media', import.meta.url).pathname, baseURL: '/_mock', maxAge: 0 }] } },
  // Карты кода посетителям не отдаём: infra/Dockerfile уносит их из сборки в Sentry
  sourcemap: { client: 'hidden', server: false },
  vite: {
    define: { ...known, __VERSION__: JSON.stringify(version) },
    plugins: [tailwindcss()],
    // Заплатка под GPL внутри jassub: вместо неё своя
    resolve: { alias: { 'rvfc-polyfill': decodeURIComponent(new URL('./app/utils/videoFrames.ts', import.meta.url).pathname) } },
    server: { strictPort: true },
    // У jassub внутри свой воркер и WASM: предсборка зависимостей теряет их адреса
    optimizeDeps: { exclude: ['jassub'], include: ['jassub > throughput'] },
    worker: { format: 'es' },
  },
  typescript: { strict: true },

  i18n: {
    defaultLocale: 'ru',
    strategy: 'no_prefix',
    detectBrowserLanguage: { useCookie: true, cookieKey: 'dc_lang', fallbackLocale: 'en' },
    // Язык — папка в locales/ в корне репозитория: новый подхватывается сам (locales/README.md)
    langDir: '../../../locales',
    locales: languages().map(({ code, name, files }) => ({ code, language: code, name, files: files.map(f => `${code}/${f}`) })),
  },

  icon: {
    provider: 'none',
    serverBundle: false,
    fallbackToApi: false,
    clientBundle: { scan: { globInclude: ['app/**/*.{vue,ts}'] }, sizeLimitKb: 512 },
  },

  eslint: { config: { stylistic: false } },
})

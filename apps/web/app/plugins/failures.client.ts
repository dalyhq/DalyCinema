import type { FailureBody } from '~/api/types'
import { api } from '~/api/client'

/** За одно открытие сайта: сломанный цикл не должен завалить сервер */
const MOST = 10

/** Ошибки сайта уходят разработчикам через свой сервер, если это включил администратор и не выключил человек */
export default defineNuxtPlugin((nuxt) => {
  const auth = useAuth()
  const router = useRouter()
  const seen = new Set<string>()
  router.afterEach(to => step('screen', screenOf(to.path)))
  const report = (e: unknown) => {
    if (!auth.me?.errors || auth.me.settings.shareProblems === false || seen.size >= MOST) return
    const c = caught(e, location.origin)
    const key = c && `${c.kind} ${c.message} ${c.frames[0]!.file}:${c.frames[0]!.line}:${c.frames[0]!.column}`
    if (!c || seen.has(key!)) return
    seen.add(key!)
    void api.post('/errors', { ...c, message: c.message.slice(0, 500), frames: c.frames.slice(0, 50), screen: screenOf(router.currentRoute.value.path), app: __VERSION__, trail: trail() } satisfies FailureBody).catch(() => {})
  }
  nuxt.hook('vue:error', report)
  nuxt.hook('app:error', report)
  addEventListener('error', e => report(e.error))
  addEventListener('unhandledrejection', e => report(e.reason))
})

import type { Impression } from '~/api/types'
import { api } from '~/api/client'

type What = Pick<Impression, 'titleId' | 'external' | 'shelf' | 'place'>
const DWELL = 1000
const queue = impressionQueue(batch => api.post('/impressions', batch))
const waits = new WeakMap<Element, { what: () => What | null, timer?: ReturnType<typeof setTimeout> }>()
let eye: IntersectionObserver | null = null

/** Один наблюдатель на все карточки: показом считается секунда, когда видно хотя бы половину */
function watcher() {
  if (eye) return eye
  eye = new IntersectionObserver((list) => {
    for (const e of list) {
      const w = waits.get(e.target)
      if (!w) continue
      clearTimeout(w.timer)
      if (e.isIntersecting) w.timer = setTimeout(() => { const what = w.what(); if (what && document.visibilityState === 'visible') { seen(what, 'shown'); eye!.unobserve(e.target) } }, DWELL)
    }
  }, { threshold: 0.5 })
  const leave = () => queue.leave(batch => api.beacon('/impressions', batch))
  addEventListener('pagehide', leave)
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'hidden') leave() })
  return eye
}
export const seen = (what: What, event: Impression['event']) => queue.add({ ...what, event })

/** Карточка на полке рекомендаций: показ запишется сам, об открытии говорит она */
export function useSeen(el: Readonly<Ref<HTMLElement | null>>, what: () => What | null) {
  watch(el, (now, _, clean) => {
    if (!now || !what()) return
    waits.set(now, { what })
    watcher().observe(now)
    clean(() => { clearTimeout(waits.get(now)?.timer); waits.delete(now); eye?.unobserve(now) })
  }, { flush: 'post', immediate: true })
  return () => { const w = what(); if (w) seen(w, 'opened') }
}

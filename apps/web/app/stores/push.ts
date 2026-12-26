import type { PushState } from '~/api/types'
import { ApiFailure, api } from '~/api/client'

/** Уведомления на это устройство, когда сайт закрыт. Включены ли они, знает сервер: их могли убрать с другого устройства */
export const usePush = defineStore('push', () => {
  const { locale } = useI18n()
  const state = shallowRef<PushState | null>(null)
  const error = shallowRef<unknown>(null)
  const old = computed(() => error.value instanceof ApiFailure && [404, 405].includes(error.value.status))
  const barrier = ref(pushBarrier(pushPlace()))
  const mine = computed(() => state.value?.devices.find(d => d.current) ?? null)
  /** Что сервер знает о подписке: адрес и язык. Пусто — здесь не включали */
  const sent = useLocalStorage('dc_push', '')
  const mark = (s: PushSubscription) => `${s.endpoint} ${locale.value}`

  async function load() {
    try { state.value = await api.get<PushState>('/me/push'); error.value = null }
    catch (e) { error.value = e }
  }
  const registration = () => navigator.serviceWorker.getRegistration('/')
  async function subscribe(renew = false) {
    const key = keyBytes(state.value!.key)
    await navigator.serviceWorker.register('/push-sw.js')
    const manager = (await navigator.serviceWorker.ready).pushManager
    let s = await manager.getSubscription()
    // Сервер сменил ключ: старая подписка его писем не примет
    if (s && !sameKey(s.options.applicationServerKey, key)) { await s.unsubscribe(); s = null }
    s ??= await manager.subscribe({ userVisibleOnly: true, applicationServerKey: key })
    await api.put('/me/push', { web: s.toJSON(), renew })
    sent.value = mark(s)
  }
  /** По нажатию: браузер спросит разрешение. false — не разрешили */
  async function enable(): Promise<boolean> {
    // Первым делом: Safari показывает вопрос только сразу после нажатия
    const answer = await Notification.requestPermission()
    barrier.value = pushBarrier(pushPlace())
    if (answer !== 'granted') return false
    await load()
    if (error.value) throw error.value
    await subscribe()
    useLive().popups = false
    await load()
    return true
  }
  /** Забыть подписку в самом браузере: письма, которые ещё в пути, пропадут */
  async function forget() {
    if (!sent.value) return
    sent.value = ''
    try { await (await (await registration())?.pushManager.getSubscription())?.unsubscribe() } catch { /* браузер уже забыл её сам */ }
  }
  async function remove(id: string) {
    const here = id === mine.value?.id
    await api.del(`/me/push/${id}`)
    if (here) await forget()
    await load()
  }
  /** При запуске: браузер мог сменить адрес, человек — язык. Нового разрешения не спрашивает */
  async function start() {
    if (!sent.value || barrier.value) return
    await load()
    if (!state.value) return
    if (!mine.value) { await forget(); return }
    try {
      const s = await (await registration())?.pushManager.getSubscription()
      if (!s || mark(s) !== sent.value) await subscribe(true)
    }
    catch { /* останется прежняя: сервер уберёт её, когда она умрёт */ }
  }
  // Нажали на уведомление, а сайт уже открыт: страницу меняет он сам, без перезагрузки
  navigator.serviceWorker?.addEventListener('message', (e: MessageEvent) => {
    const m = e.data as { type?: string, href?: string } | null
    if (m?.type !== 'open' || !/^\/(?!\/)/.test(m.href ?? '')) return
    navigateTo(m.href)
    useInbox().notices()
  })
  const test = () => api.post<{ ok: boolean, error?: string }>('/me/push/test')
  return { state, old, error, barrier, mine, sent, load, enable, remove, forget, start, test }
})

import type { DeviceCommand, LiveHear, Notice } from '~/api/types'
import { api, type Socket } from '~/api/client'

/** Живая связь с сервером: пульт с другого своего устройства, уведомления сразу, конец доступа. */
export const useLive = defineStore('live', () => {
  const ui = useUi()
  const auth = useAuth()
  const inbox = useInbox()
  const { t } = useI18n()
  const linked = ref(false)
  /** Показывать уведомления браузера: решают на каждом устройстве отдельно */
  const popups = useLocalStorage('dc_popups', false)
  function popup(n: Notice) {
    if (!popups.value || !document.hidden || !('Notification' in window) || Notification.permission !== 'granted') return
    const x = new Notification(n.title, { body: n.text, icon: '/apple-touch-icon.png', tag: n.id })
    x.onclick = () => { window.focus(); navigateTo(n.href); x.close() }
  }
  /** Плеер, пока открыт, слушает команды сам: вернул true — взял */
  let player: ((c: DeviceCommand) => boolean) | null = null
  const listen = (fn: (c: DeviceCommand) => boolean) => { player = fn; return () => { if (player === fn) player = null } }

  function command(c: DeviceCommand, from: string) {
    if (c.type === 'message') { ui.toast(c.text ? `${from}: ${c.text}` : from, { long: true }); return }
    if (player?.(c)) return
    if (!c.titleId) return
    if (c.type === 'open') navigateTo(`/title/${c.titleId}`)
    else if (c.type === 'play') { ui.toast(t('remote.from', { name: from })); navigateTo({ path: `/watch/${c.titleId}`, query: { ...(c.episodeId && { e: c.episodeId }), ...(c.positionMs != null && { t: String(Math.round(c.positionMs / 1000)) }) } }) }
  }
  function hear(m: LiveHear) {
    if (m.type === 'command') command(m.command, m.from)
    else if (m.type === 'notice') { inbox.refresh(); popup(m.notice); ui.toast([m.notice.title, m.notice.text].filter(Boolean).join('. '), { key: 'notice', ...(m.notice.href && { action: t('pl.open'), onAction: () => { navigateTo(m.notice.href!) } }) }) }
    else if (m.type === 'settings') auth.hearSettings(m.settings)
    else if (m.type === 'title') changed.emit(m.titleId)
    else if (m.type === 'access') auth.ended(m.code, m.message)
  }
  /** У тайтла поменяли озвучку или другой выбор */
  const changed = useEventBus<string>('title')
  let s: Socket | null = null
  /** Команда с пульта приходит в окно, которым пользовались последним */
  const here = () => { if (s?.readyState === 1 && document.hasFocus()) s.send('{"type":"here"}') }
  useEventListener(window, 'focus', here)
  let timer: ReturnType<typeof setTimeout> | undefined
  let fails = 0
  let lost = false
  function connect() {
    if (s || !auth.me?.roles.length) return
    const own = s = api.socket('/me/live')
    own.onopen = () => { linked.value = true; fails = 0; here(); if (lost) auth.refresh(); lost = false }
    own.onmessage = (e) => { try { hear(JSON.parse(e.data as string) as LiveHear) } catch { /* чужое сообщение */ } }
    own.onclose = () => { if (s !== own) return; s = null; linked.value = false; lost = true; clearTimeout(timer); timer = setTimeout(connect, Math.min(600_000, 2000 * 3 ** fails++)) }
  }
  // Ноутбук открыли — не ждём, пока выйдет пауза
  useEventListener(document, 'visibilitychange', () => { if (!document.hidden && !s && lost) { clearTimeout(timer); connect() } })
  return { linked, popups, connect, listen }
})

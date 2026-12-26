import type { NoticeKind, Role } from '~/api/types'

/** Почему уведомления здесь не включить: ios — сайт не на экране «Домой», http — адрес без шифрования */
export type PushBarrier = 'ios' | 'http' | 'none' | 'denied'
export interface PushPlace { secure: boolean, push: boolean, ios: boolean, installed: boolean, permission: NotificationPermission }
export function pushBarrier(p: PushPlace): PushBarrier | null {
  if (!p.secure) return 'http'
  // На iPhone и iPad служба уведомлений появляется только у установленного сайта
  if (!p.push) return p.ios && !p.installed ? 'ios' : 'none'
  return p.permission === 'denied' ? 'denied' : null
}
export function pushPlace(): PushPlace {
  // iPad называет себя Маком, но у Мака нет касаний
  const ios = /iPhone|iPad|iPod/.test(navigator.userAgent) || (/Macintosh/.test(navigator.userAgent) && navigator.maxTouchPoints > 1)
  const push = 'serviceWorker' in navigator && 'PushManager' in window && 'Notification' in window
  return { secure: window.isSecureContext, push, ios, installed: matchMedia('(display-mode: standalone)').matches, permission: push ? Notification.permission : 'default' }
}

/** О чём сообщать: виды собраны так, как их понимает человек. role — кому такое вообще приходит */
export const PUSH_TOPICS: { id: string, kinds: NoticeKind[], role?: Role }[] = [
  { id: 'episode', kinds: ['episode'] },
  { id: 'released', kinds: ['released'] },
  { id: 'mine', kinds: ['available', 'approved', 'declined'] },
  { id: 'invite', kinds: ['invite'] },
  { id: 'friends', kinds: ['friend', 'advice'] },
  { id: 'request', kinds: ['request'], role: 'approver' },
  { id: 'report', kinds: ['report'], role: 'admin' },
  { id: 'problem', kinds: ['problem'], role: 'admin' },
]
/** Виды без записи здесь включены: сервер мог узнать новый раньше сайта */
export const withTopic = (off: string[], kinds: NoticeKind[], on: boolean) => [...off.filter(k => !kinds.includes(k as NoticeKind)), ...(on ? [] : kinds)]

/** Ключ сервера в том виде, который понимают все браузеры */
export const keyBytes = (key: string) => Uint8Array.from(atob(key.replaceAll('-', '+').replaceAll('_', '/')), c => c.charCodeAt(0))
export const sameKey = (a: ArrayBuffer | null | undefined, b: Uint8Array) => !!a && a.byteLength === b.length && new Uint8Array(a).every((x, i) => x === b[i])

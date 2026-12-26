// Уведомления, когда сайт закрыт. Только они: страниц и файлов не хранит, запросов не перехватывает
self.addEventListener('install', () => self.skipWaiting())

self.addEventListener('push', (e) => { if (e.data) e.waitUntil(show(e.data.json())) })
self.addEventListener('notificationclick', (e) => {
  e.notification.close()
  e.waitUntil(open(e.notification.data))
})
// Браузер сменил подписку сам. Отключённую с другого устройства сервер так не вернёт
self.addEventListener('pushsubscriptionchange', e => e.waitUntil((async () => {
  const { key } = await (await fetch('/api/me/push')).json()
  const pad = key.replaceAll('-', '+').replaceAll('_', '/')
  const web = e.newSubscription ?? await self.registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: Uint8Array.from(atob(pad), c => c.charCodeAt(0)) })
  await fetch('/api/me/push', { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ web, renew: true }) })
})()))

const windows = () => self.clients.matchAll({ type: 'window', includeUncontrolled: true })
/** Молчание в ответ на письмо Safari считает нарушением и отбирает разрешение */
const strict = /Safari/.test(navigator.userAgent) && !/Chrom|Firefox/.test(navigator.userAgent)

async function show(n) {
  // Открытая перед глазами страница уже сказала об этом сама
  if (n.kind !== 'test' && !strict && (await windows()).some(w => w.focused && w.visibilityState === 'visible')) return
  // Тот же tag: повтор и дополнение заменяют прежнее уведомление
  await self.registration.showNotification(n.title, { body: n.text, tag: n.id, icon: n.image ?? '/icon-512.png', data: { id: n.id, kind: n.kind, href: n.href } })
}

async function open({ id, kind, href }) {
  const url = new URL(href, self.location.origin)
  if (url.origin !== self.location.origin) return
  const read = kind === 'test' ? null : fetch('/api/notifications/read', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ ids: [id] }) }).catch(() => {})
  // Вкладку, где идёт кино, не занимаем
  const tabs = (await windows()).filter(w => !new URL(w.url).pathname.startsWith('/watch/'))
  const tab = tabs.find(w => w.url === url.href) ?? tabs.find(w => w.visibilityState === 'visible') ?? tabs[0]
  if (tab) {
    tab.postMessage({ type: 'open', href })
    await tab.focus().catch(() => {})
  }
  else await self.clients.openWindow(url.href)
  await read
}

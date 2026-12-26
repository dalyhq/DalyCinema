// Доступ человека: одинаков у людей, приглашений и наборов
import type { AdminUser, Limits, People, PersonRow, PersonStatus, Role } from '~/api/types'

export interface Access { roles: Role[], libraryIds: string[] | null, maxAge: number | null, limits: Limits }
export const NO_LIMITS: Limits = { streams: null, height: null, transcode: true, requestsPerWeek: null, autoApprove: false, downloadsGb: null, download: false, offline: null }
/** Правило сервера, пока администратор не решил сам: скачанное потом не ограничить ни экранами, ни возрастом */
export const takesOffline = ({ roles, libraryIds, maxAge, limits: l }: Access) => roles.includes('admin')
  || (l.offline ?? (l.download || roles.includes('downloader') || (maxAge == null && !libraryIds && l.streams == null && l.height == null && l.transcode)))
export const AGES = [0, 6, 12, 16, 18]

export const accessOf = (x: Partial<Access>): Access => ({ roles: [...(x.roles ?? ['viewer'])], libraryIds: x.libraryIds ? [...x.libraryIds] : null, maxAge: x.maxAge ?? null, limits: { ...NO_LIMITS, ...x.limits } })

/** Чего нет на сервере: ничего, просит, просит без одобрения или выбирает раздачу сам */
export const ACCESS_WAYS = ['none', 'ask', 'auto', 'self'] as const
export type AccessWay = typeof ACCESS_WAYS[number]
export const wayOf = (a: Pick<Access, 'roles' | 'limits'>): AccessWay => (a.roles.some(r => r === 'finder' || r === 'downloader' || r === 'admin') ? 'self' : a.limits.requestsPerWeek === 0 ? 'none' : a.limits.autoApprove ? 'auto' : 'ask')
/** Что из этого есть на сервере: без загрузок сам не выберет никто, без заявок никто не попросит */
export const waysHere = (downloads: boolean, requests: boolean): AccessWay[] => ACCESS_WAYS.filter(w => (w === 'none' ? downloads || requests : w === 'self' ? downloads : requests))
export const wayHere = (a: Pick<Access, 'roles' | 'limits'>, downloads: boolean, requests: boolean): AccessWay => {
  const way = wayOf(downloads ? a : { ...a, roles: a.roles.filter(r => r === 'viewer' || r === 'approver') })
  return way === 'self' || requests ? way : 'none'
}
/** Свой домашний агент: пока не решено иначе — у тех, кто сам выбирает раздачи */
export const mayOwnPlugins = (a: Pick<Access, 'limits' | 'maxAge'>) => a.limits.ownPlugins ?? a.maxAge == null
export const mayOwnAgent = (a: Pick<Access, 'roles' | 'limits'>) => a.limits.ownAgent ?? wayOf(a) === 'self'
/** Другой способ меняет только своё: медиатеки, возраст и прочие права остаются */
export function withWay(a: Pick<Access, 'roles' | 'limits'>, way: AccessWay): Pick<Access, 'roles' | 'limits'> {
  const roles: Role[] = a.roles.filter(r => r !== 'finder' && r !== 'downloader')
  if (!roles.includes('viewer')) roles.unshift('viewer')
  if (way === 'self') roles.push('finder')
  return { roles, limits: { ...a.limits, autoApprove: way === 'auto', requestsPerWeek: way === 'none' ? 0 : a.limits.requestsPerWeek || null } }
}
export const withRole = (roles: Role[], role: Role, on: boolean) => [...roles.filter(r => r !== role), ...(on ? [role] : [])]

/** Сервер до договора 2 отдаёт просто список людей без состояний */
export function toPeople(r: People | AdminUser[], q = '', status = '', role = ''): People {
  if (!Array.isArray(r)) return r
  const all = r.map((u): PersonRow => ({ limits: { ...NO_LIMITS }, accessUntil: null, note: null, invitedBy: null, devices: 0, nowPlaying: null, watchedMs30: 0, ...u, status: u.roles.length ? 'active' : 'waiting' }))
  const count = (s: PersonStatus) => all.filter(p => p.status === s).length
  const items = all.filter(p => (!q || fold(`${p.name} ${p.email ?? ''}`).includes(fold(q))) && (!status || p.status === status) && (!role || p.roles.includes(role as Role)))
  return { items, counts: { active: count('active'), waiting: count('waiting'), blocked: count('blocked'), expired: count('expired') } }
}
/** Конец выбранного дня по часам администратора: «до 5 мая» включает 5 мая */
export const dayEnd = (day: string) => new Date(`${day}T23:59:59`).toISOString()
export const dayOf = (iso: string) => { const d = new Date(iso); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}` }

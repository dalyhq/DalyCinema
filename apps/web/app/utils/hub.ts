// DalyHub в управлении: что сказать о людях прежнего центра входа
import type { HubState } from '~/api/types'

type Former = HubState['former'][number]
export const hostOf = (url: string) => (URL.canParse(url) ? new URL(url).host : url)
/** Кого можно перевести: Хаб его знает, и второго аккаунта здесь нет */
export const movable = (f: Former) => Math.max(0, (f.known ?? 0) - f.conflicts)
/** Подписи — `hub.who.<…>` */
export const formerNote = (f: Former) => (f.known == null ? 'unknown' : !f.known ? 'strangers' : movable(f) ? 'ready' : 'twins')
export const hubPage = (url: string, path: string) => `${url.replace(/\/+$/, '')}/${path}`

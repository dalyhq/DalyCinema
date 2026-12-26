// Готовые приложения: с какой системы зашли и как она называется
import type { AppFile } from '~/api/types'

export type AppPlace = AppFile['platform'] | 'ios'
/** iPad называет себя компьютером Mac, выдаёт его только касание */
export function appHere(ua: string, touches: number): AppPlace | null {
  if (/iPhone|iPod|iPad/.test(ua) || (ua.includes('Macintosh') && touches > 1)) return 'ios'
  // Браузер шлема называет себя и Android: шлем проверяем раньше
  if (/OculusBrowser|\bQuest\b/.test(ua)) return 'quest'
  if (ua.includes('Android')) return 'android'
  return ua.includes('Windows NT') ? 'windows' : ua.includes('Macintosh') ? 'macos' : null
}
/** Имя, под которым приложение ищут, и имя системы для «… и новее» */
export const APP_NAMES: Record<AppFile['platform'], string> = { android: 'Android', quest: 'Meta Quest', windows: 'Windows', macos: 'Mac' }
const SYSTEMS: Partial<Record<AppFile['platform'], string>> = { macos: 'macOS', quest: 'Horizon\u00A0OS' }
export const appSystem = (a: Pick<AppFile, 'platform' | 'minOs'>) => `${SYSTEMS[a.platform] ?? APP_NAMES[a.platform]}\u00A0${a.minOs}`
export const appLink = (a: Pick<AppFile, 'file'>) => `/api/apps/${a.file}`

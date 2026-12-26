// Вход на сайт плагина: свой у человека и общий у администратора
import type { PluginAccount, PluginLogin, PluginSignIn } from '~/api/types'

export const WAY_ICONS: Record<PluginLogin['kind'], string> = { none: 'ph:prohibit', password: 'ph:password', cookie: 'ph:cookie', token: 'ph:key', oauth: 'ph:sign-in' }

/** Способы, которые есть смысл показать: «без входа» — это просто ничего не подключать */
export const waysOf = (s?: PluginSignIn | null): PluginLogin[] => (s?.ways ?? []).filter(w => w.kind !== 'none')

/** Чем сейчас занят аккаунт, одним словом */
export type AccountMood = 'none' | 'connected' | 'login' | 'soon' | 'shared' | 'off' | 'works'
export function accountMood(p: { account?: PluginAccount | null, shared?: boolean, own?: boolean, enabled?: boolean, needsAccount?: boolean }, now = Date.now()): AccountMood {
  const a = p.account
  if (p.own && p.enabled === false) return 'off'
  // Личному плагину, которому вход не нужен, подключать нечего
  if (!a || a.state === 'none') return p.own ? (p.needsAccount ? 'none' : 'works') : p.shared ? 'shared' : 'none'
  if (a.state === 'login') return 'login'
  // За три дня до конца уже пора предупредить
  if (a.endsAt && Date.parse(a.endsAt) - now < 3 * 86_400_000) return 'soon'
  return 'connected'
}
export const ACCOUNT_ICONS: Record<AccountMood, string> = { none: 'ph:circle-dashed', connected: 'ph:check-circle', login: 'ph:sign-in', soon: 'ph:hourglass-medium', shared: 'ph:users', off: 'ph:pause-circle', works: 'ph:check-circle' }

/** Начатый вход через сайт: вкладка уходит туда и возвращается уже на другую страницу */
const KEY = 'dc_plugin_oauth'
export interface OAuthTrip { state: string, base: string, name: string }
export const startTrip = (t: OAuthTrip) => sessionStorage.setItem(KEY, JSON.stringify(t))
export function endTrip(back: string): OAuthTrip | null {
  const raw = sessionStorage.getItem(KEY)
  sessionStorage.removeItem(KEY)
  try { const t = JSON.parse(raw ?? 'null') as OAuthTrip | null; return t && back.split('.')[0] === t.state ? t : null }
  catch { return null }
}

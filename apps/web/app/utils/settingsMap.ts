// Карта настроек: разделы и что в них лежит. По ней же ищет поле поиска, поэтому строки без записи здесь не находятся
export const SETTINGS_PARTS = ['playback', 'audio', 'home', 'taste', 'look', 'devices', 'notices', 'plugins', 'me'] as const
export type SettingsPart = (typeof SETTINGS_PARTS)[number]
export const SETTINGS_ICONS: Record<SettingsPart, string> = { playback: 'ph:play-circle', audio: 'ph:subtitles', home: 'ph:house', taste: 'ph:thumbs-up', look: 'ph:layout', devices: 'ph:devices', notices: 'ph:bell', plugins: 'ph:puzzle-piece', me: 'ph:user-circle' }
export interface SettingRow { part: SettingsPart, id: string, /** ключ словаря */ name: string }
const row = (part: SettingsPart, id: string, name: string): SettingRow => ({ part, id, name })
export const SETTINGS_ROWS: SettingRow[] = [
  row('plugins', 'ownPlugins', 'myPlugin.title'), row('plugins', 'accounts', 'acct.title'), row('plugins', 'watching', 'acct.watching'),
  row('playback', 'next', 'settings.next'), row('playback', 'still', 'settings.still'), row('playback', 'spoil', 'spoil.title'), row('playback', 'recap', 'settings.skip.recap'), row('playback', 'opening', 'settings.skip.opening'), row('playback', 'ending', 'settings.skip.ending'), row('playback', 'credits', 'settings.skip.credits'),
  row('playback', 'back', 'settings.stepBack'), row('playback', 'forward', 'settings.stepForward'), row('playback', 'speed', 'settings.keepSpeed'), row('playback', 'full', 'settings.autoFull'), row('playback', 'remaining', 'settings.remaining'),
  row('playback', 'quality', 'player.quality'), row('playback', 'rateHome', 'settings.rateHome'), row('playback', 'rateAway', 'settings.rateAway'),
  row('audio', 'langs', 'settings.audio'), row('audio', 'studios', 'settings.studios'), row('audio', 'subMode', 'settings.subMode'), row('audio', 'subLang', 'settings.subLang'), row('audio', 'subStyle', 'subst.title'),
  row('home', 'shelves', 'settings.shelves'), row('home', 'own', 'myShelf.mine'), row('home', 'hideWatched', 'settings.hideWatched'), row('home', 'rows', 'settings.libraryRows'),
  row('taste', 'facets', 'taste.facets'), row('taste', 'people', 'taste.people'), row('taste', 'companions', 'taste.companions'), row('taste', 'reset', 'taste.reset'),
  row('look', 'lang', 'settings.lang'), row('look', 'view', 'settings.view'), row('look', 'size', 'settings.posterSize'), row('look', 'dates', 'settings.dates'), row('look', 'calm', 'settings.calm'),
  row('devices', 'devices', 'settings.devicesIn'), row('devices', 'remote', 'remote.devices'), row('devices', 'apps', 'apps.title'), row('devices', 'computers', 'ownAgent.mine'),
  row('notices', 'here', 'push.here'), row('notices', 'about', 'push.about'), row('notices', 'quiet', 'push.quiet'),
  row('me', 'account', 'settings.account'), row('me', 'password', 'entry.password'), row('me', 'lists', 'lists.title'), row('me', 'privacy', 'settings.privacy'), row('me', 'problem', 'problem.act'), row('me', 'shareProblems', 'problem.share'), row('me', 'delete', 'acct.remove'),
]
/** Все слова запроса есть в названии; не нашлось — ищем ещё и по разделу */
export function findSettings<T extends { label: string, where: string }>(rows: T[], q: string): T[] {
  const words = q.toLowerCase().replaceAll('ё', 'е').split(/\s+/).filter(Boolean)
  if (!words.length) return []
  const by = (text: (r: T) => string) => rows.filter((r) => { const s = text(r).toLowerCase().replaceAll('ё', 'е'); return words.every(w => s.includes(w)) })
  const named = by(r => r.label)
  return named.length ? named : by(r => `${r.label} ${r.where}`)
}

/** Знаки возможностей плагина и своих источников: чужие логотипы не рисуем */
const SIGNS: Record<string, string> = {
  indexer: 'ph:magnet', subtitles: 'ph:subtitles', shelves: 'ph:rows', metadata: 'ph:article', events: 'ph:broadcast',
  actions: 'ph:lightning', schedule: 'ph:clock-clockwise', markers: 'ph:skip-forward', pages: 'ph:browser', watching: 'ph:eye', section: 'ph:layout',
  html: 'ph:globe-simple', json: 'ph:brackets-curly', rss: 'ph:rss-simple', torznab: 'ph:tree-structure', plugin: 'ph:puzzle-piece',
  tmdb: 'ph:film-slate', anilist: 'ph:sparkle', tvmaze: 'ph:television-simple', library: 'ph:folders',
}
export const signOf = (ability?: string | null) => SIGNS[ability ?? ''] ?? 'ph:puzzle-piece'

/** Чем плагин занят прежде всего: события и расписание есть у многих и мало что говорят */
const MAIN = ['indexer', 'subtitles', 'metadata', 'shelves', 'markers', 'section', 'pages', 'watching', 'actions', 'events', 'schedule']
export const mainAbility = (provides?: readonly string[] | null) => MAIN.find(a => provides?.includes(a)) ?? null

/** Имена значков, которые плагин может дать своему действию */
const DEEDS: Record<string, string> = { refresh: 'ph:arrows-clockwise', link: 'ph:link', download: 'ph:download-simple', star: 'ph:star', bell: 'ph:bell', trash: 'ph:trash' }
export const deedIcon = (name?: string | null) => DEEDS[name ?? ''] ?? signOf('actions')

/** Картинка с нашего сервера или прямо в ответе. По чужим адресам браузер не ходит */
export const ownImage = (url?: string | null) => (url && /^(?:\/(?![/\\])|data:image\/(?:png|jpeg|webp|svg\+xml)[;,])/i.test(url) ? url : null)

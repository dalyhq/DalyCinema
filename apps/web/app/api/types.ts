// Контракт API DalyCinema. Сервер (crates/server) и приложения Apple повторяют эти типы.
// Длительности — миллисекунды, время — RFC 3339. Поле с `?` может отсутствовать или быть null.

// ─── Общее ───

export interface ApiError { error: { code: string, message: string, /** у какого поля ошибка */ field?: string | null,
  /** 409 streams_limit: кто занял экраны и сколько их можно */ playing?: { id: string, title: string, episode: string | null, device: string | null }[], limit?: number,
  /** 409 requests_limit: когда можно снова */ until?: string,
  /** 503 torrent_slow: сколько участников отвечает и сколько файла уже пришло */ peers?: number, downBps?: number, doneBytes?: number } }
export interface Page<T> { items: T[], nextCursor?: string | null, total?: number | null }

/** Адрес картинки, например `/api/images/<id>`. Размер — `?w=480` (сервер уменьшает и кеширует), `?logo=<id>` — с названием поверх кадра (только пара одного тайтла). */
export type ImageUrl = string

export type Kind = 'movie' | 'series'
/** viewer — смотрит и просит; finder — сам выбирает раздачу и сразу смотрит; downloader — ещё и оставляет её на сервере;
 *  approver — решает чужие заявки. Права складываются, downloader включает finder */
export type Role = 'viewer' | 'finder' | 'downloader' | 'approver' | 'admin'
export type MarkerType = 'recap' | 'opening' | 'ending' | 'preview' | 'credits'
export type SkipMode = 'ask' | 'auto' | 'never'
export type DubType = 'original' | 'dub' | 'multi' | 'two' | 'single' | 'author' | 'unknown'

// ─── Вход ───

/** GET /api/auth/methods — без входа */
export interface AuthMethods {
  serverName: string
  version: string
  /** Кнопка входа: переход на GET /api/auth/oidc/login?next=/путь */
  oidc?: { name: string } | null
  /** Аварийный пароль: POST /api/auth/password { password } → 204 и cookie */
  password: boolean
  /** Язык названий и описаний на сервере: ru, en, … */
  language?: string
  /** Своё лицо сервера; css уже очищен сервером */
  branding?: { loginText: string | null, css: string | null, accentLogo: boolean } | null
}

/** GET /api/me; 401 — не вошёл. PATCH /api/me/settings — частичные Settings → Settings. POST /api/auth/logout → 204 */
export interface Me {
  id: string
  name: string
  email?: string | null
  avatarUrl?: string | null
  /** Пусто — «ждём доступа» */
  roles: Role[]
  settings: Settings
  /** Язык названий и описаний на сервере: ru, en, … */
  language?: string
  /** Что из личного видит администратор */
  privacy?: { adminsSeeHistory: boolean } | null
  /** До какого дня открыт доступ */
  accessUntil?: string | null
  limits?: Limits
  /** Может скачивать в приложение для просмотра без сети. Нет поля — сервер этого не умеет */
  offline?: boolean
}

export interface Settings {
  /** Языки озвучки по порядку предпочтения, ISO 639-1: ['ru', 'en']; 'orig' — оригинал */
  audioLangs: string[]
  /** id студий по порядку предпочтения */
  audioStudios: string[]
  subtitleLang?: string | null
  /** off — нет; forced — надписи и песни; auto — полные, если озвучка не на языке субтитров; always — всегда */
  subtitleMode: 'off' | 'forced' | 'auto' | 'always'
  skip: { recap: SkipMode, opening: SkipMode, ending: SkipMode, credits: SkipMode }
  autoplayNext: boolean
  /** Потолок качества вне прямого воспроизведения */
  quality: Quality
  // Дальше — то, чего старый сервер не присылает: недостающее заполняет fullSettings()
  home?: HomeSettings
  catalog?: { view: CatalogView, size: CatalogSize }
  subtitleStyle?: SubtitleStyle
  player?: PlayerSettings
  dates?: 'auto' | 'dmy' | 'mdy' | 'ymd'
  reduceMotion?: boolean
}
export interface HomeSettings {
  /** Порядок полок: id из GET /api/home и /api/explore. Полок, которых здесь нет, — в конце */
  sections: { id: string, hidden: boolean }[]
  hideWatched: boolean
  /** Медиатеки, у которых на главной своя полка: id полки — library:<id> */
  rows: string[]
}
export type CatalogView = 'poster' | 'thumb' | 'list'
export type CatalogSize = 's' | 'm' | 'l'
export interface SubtitleStyle {
  /** Проценты: 50…250 */
  size: number
  font: 'default' | 'serif' | 'mono' | 'casual'
  color: string
  /** Подложка и её непрозрачность 0…1 */
  background: string
  opacity: number
  outline: 'none' | 'outline' | 'shadow'
  /** Процентов от низа кадра: 0…40 */
  position: number
}
export interface PlayerSettings {
  skipBackMs: number
  skipForwardMs: number
  /** Через сколько серий подряд спросить «Ещё смотрите?»; null — не спрашивать */
  stillWatching: number | null
  rememberSpeed: boolean
  /** Последняя выбранная, 0,25…4: действует при rememberSpeed */
  speed?: number
  /** Справа под таймлайном — сколько осталось, а не длительность */
  showRemaining: boolean
  autoFullscreen: boolean
  /** Бит/с; null — без предела */
  maxBitrate: { home: number | null, away: number | null }
}

/** Вход телевизора и приложений по коду.
 *  POST /api/auth/device/start { name, platform } → DeviceStart
 *  POST /api/auth/device/poll { deviceCode } → { status: 'pending' } | { status: 'ok', token } ; 404 — истёк
 *  Токен: `Authorization: Bearer <token>`
 *  На сайте: GET /api/auth/device/{userCode} → { name, platform }; POST /api/auth/device/{userCode}/approve → 204 */
export interface DeviceStart { deviceCode: string, userCode: string, verifyUrl: string, intervalMs: number, expiresInMs: number }
/** Вход по QR-коду: сайт показывает `url` вошедшему человеку, приложение считывает камерой адрес сервера и ключ после «#».
 *  POST /api/auth/device/offer → DeviceOffer; GET …/offer/{id} → { device } — кто вошёл, 404 — истёк; DELETE — код больше не нужен
 *  POST /api/auth/device/accept { key, name, platform } → { token }; 404 — код истёк или уже использован */
export interface DeviceOffer { id: string, url: string, expiresInMs: number }
export interface DeviceOffered { device: Pick<Device, 'id' | 'name' | 'platform'> | null }
/** GET /api/me/devices → Device[]; DELETE /api/me/devices/{id} → 204 */
export interface Device { id: string, name: string, platform: string, current: boolean, lastSeenAt: string, createdAt: string }

// ─── Каталог ───

export interface TitleCard {
  id: string
  kind: Kind
  anime: boolean
  title: string
  originalTitle?: string | null
  year?: number | null
  rating?: number | null
  ageRating?: string | null
  runtimeMs?: number | null
  genres: string[]
  overview?: string | null
  poster?: ImageUrl | null
  backdrop?: ImageUrl | null
  /** Надпись с прозрачным фоном: на витрине и странице — вместо названия текстом */
  logo?: ImageUrl | null
  seasonCount: number
  episodeCount: number
  /** Есть озвучка не на языке оригинала / есть субтитры */
  hasDub: boolean
  hasSubs: boolean
  /** Лучшая высота кадра: 2160, 1080, 720… */
  height?: number | null
  inList: boolean
  /** 1 — нравится, -1 — не нравится, 0 — нет оценки */
  liked: -1 | 0 | 1
  watched: boolean
  addedAt: string
  /** Почему показано: «Потому что вы смотрели…» */
  reason?: string | null
}

/** Что запустит главная кнопка */
export interface PlayTarget {
  titleId: string
  episodeId?: string | null
  season?: number | null
  episode?: number | null
  episodeTitle?: string | null
  positionMs: number
  durationMs: number
  /** start — смотреть сначала, resume — продолжить с места, next — следующая серия */
  state: 'start' | 'resume' | 'next' | 'rewatch'
}

export interface ContinueItem { title: TitleCard, target: PlayTarget, still?: ImageUrl | null, updatedAt: string }
/** Shelf.kind = continue → items: ContinueItem[]; titles → items: TitleCard[] */
export type Shelf =
  | { id: string, kind: 'continue', title: string, reason?: string | null, items: ContinueItem[] }
  | { id: string, kind: 'titles', title: string, reason?: string | null, /** запрос для «Все»: строка параметров GET /api/titles */ query?: string | null, items: TitleCard[] }

/** GET /api/home?section=all|movies|series|anime; &all=true — вместе со спрятанными полками (для настроек) */
export interface Home { spotlight: { card: TitleCard, target: PlayTarget }[], shelves: Shelf[] }

/** GET /api/titles?kind=movie|series&anime=true|false&genre=&year=2020-2025&minRating=&inList=true&watched=true|false
 *      &sort=added|title|year|rating|random&order=asc|desc&q=&cursor=&limit=60 → Page<TitleCard>
 *  GET /api/genres?kind=&anime= → { name: string, count: number }[]
 *  Фильтры списками через запятую — см. раздел «Каталог: фильтры» */

// ─── Каталог: фильтры, выбор, любимое ───

/** GET /api/titles, /api/titles/facets, /api/titles/ids: &genres=&withoutGenres=&studios=&countries=&tags=&ageRatings=&yearFrom=&yearTo=
 *    &resolution=4k,1080,720,sd&hdr=true&audioLang=&dub=<id студии>&subLang=&status=ended|continuing&liked=true&unplayed=true
 *    &inProgress=true&library=<id>&letter=А&dubbed=true&minutesFrom=&minutesTo= (фильм или серия). Внутри поля — «или», между полями — «и».
 *    sort: ещё released|played|plays|runtime|size|critic
 *  GET /api/titles/ids → string[] (до 5000) — «выбрать всё» */
export interface FacetValue { value: string, name: string, count: number }
export interface Facets {
  genres: FacetValue[]
  studios: FacetValue[]
  countries: FacetValue[]
  tags: FacetValue[]
  ageRatings: FacetValue[]
  resolutions: FacetValue[]
  audioLangs: FacetValue[]
  subLangs: FacetValue[]
  dubs: FacetValue[]
  years: { min: number, max: number } | null
  /** С каких букв есть названия; # — всё, что не буква */
  letters: string[]
}
/** POST /api/titles/bulk { ids, action, value? } → BulkDone; value — id подборки или плейлиста */
export type BulkAction = 'list' | 'unlist' | 'watched' | 'unwatched' | 'collection' | 'playlist'
/** POST /api/admin/titles/bulk { ids, action, value? } → BulkDone */
export type AdminBulkAction = 'refresh' | 'watched' | 'unwatched' | 'delete' | 'addTags' | 'setLibrary' | 'collection' | 'playlist'
export interface BulkDone { done: number, skipped: { id: string, reason: string }[] }
/** GET /api/favorites; PUT /api/episodes/{id}/favorite, /api/people/{id}/favorite { value: boolean } → 204 */
export interface Favorites { titles: TitleCard[], episodes: { titleId: string, titleName: string, episode: Episode }[], people: Person[] }

/** GET /api/search?q= */
export interface SearchResult {
  titles: TitleCard[]
  episodes: { titleId: string, titleName: string, episode: Episode }[]
  people: Person[]
}

export interface Person { id: string, name: string, photo?: ImageUrl | null, role?: string | null, job: string }
/** GET /api/people/{id} */
export interface PersonDetail { id: string, name: string, photo?: ImageUrl | null, bio?: string | null, favorite?: boolean, titles: TitleCard[] }

export interface Episode {
  id: string
  season: number
  number: number
  title?: string | null
  overview?: string | null
  still?: ImageUrl | null
  airDate?: string | null
  durationMs?: number | null
  /** Есть видеофайл */
  available: boolean
  hasDub: boolean
  hasSubs: boolean
  positionMs: number
  watched: boolean
  favorite?: boolean
}
export interface Season { id: string, number: number, name?: string | null, year?: number | null, overview?: string | null, poster?: ImageUrl | null, episodeCount: number, watchedCount: number }

export interface AudioTrack {
  /** Постоянный id дорожки */
  id: string
  lang?: string | null
  /** «Русский» */
  langName: string
  studioId?: string | null
  studio?: string | null
  dubType: DubType
  title?: string | null
  codec: string
  channels: number
  bitrate?: number | null
  /** Отдельный файл озвучки, а не дорожка видео */
  external: boolean
  /** Сдвиг относительно этой версии видео */
  offsetMs: number
  default: boolean
}
export interface SubtitleTrack {
  id: string
  lang?: string | null
  langName: string
  title?: string | null
  format: 'ass' | 'srt' | 'vtt' | 'bitmap'
  /** Только надписи и песни */
  forced: boolean
  sdh: boolean
  external: boolean
  default: boolean
  /** Загрузил человек: такую можно удалить. DELETE /api/subtitles/{id} */
  uploaded?: boolean
  /** Нашёл сам сервер, пока смотрели */
  found?: boolean
  /** Сдвиг этого зрителя. Файл приходит без сдвига, сдвигает плеер */
  offsetMs?: number
}
/** Версия — видеофайл */
export interface Version {
  id: string
  /** «1080p BluRay» */
  label: string
  width: number
  height: number
  /** Ступень качества: 1920×804 — это 1080 */
  quality?: number
  codec: string
  hdr?: 'hdr10' | 'hlg' | 'dv' | null
  bitrate?: number | null
  sizeBytes: number
  durationMs: number
  container: string
  /** Из какой раздачи (Download.id) */
  release?: string | null
  /** Файл лежит в раздаче, а не в медиатеке */
  streaming: boolean
  audio: AudioTrack[]
  subtitles: SubtitleTrack[]
  /** Подробности о видео — для «Сведений о файле» */
  video?: {
    fps: number | null, bitDepth: number | null, profile: string | null, pixelFormat: string | null, colorSpace: string | null
    /** 3D: кадры для двух глаз рядом (sbs) или друг над другом (ou). Есть, только если об этом говорит имя файла */ stereo?: 'sbs' | 'ou'
    /** Кадр каждого глаза сжат вдвое; нет поля — имя не говорит, решает размер кадра */ half?: boolean
    /** Видео вокруг зрителя, градусов */ sphere?: 180 | 360
  } | null
  /** Можно забрать файл себе: GET /api/versions/{id}/download; субтитры — GET /api/subtitles/{id}/download */
  canSave?: boolean
  /** Только админу */
  path?: string | null
}

export interface TitlePrefs {
  audioLang?: string | null
  audioStudioId?: string | null
  dubType?: DubType | null
  /** Подпись дорожки: отличает две озвучки, у которых студия не узнана */
  audioName?: string | null
  /** Место в Version.audio. Есть только у явного выбора: он и делает озвучку основной для всех серий */
  audioIndex?: number | null
  subtitleLang?: string | null
  subtitleMode?: Settings['subtitleMode'] | null
  /** Желаемая высота версии */
  versionHeight?: number | null
  /** Раздача, выбранная человеком: другие серии играют из неё же. Меняется вместе с versionHeight */
  release?: string | null
  skip?: Partial<Settings['skip']> | null
}

/** GET /api/titles/{id} */
export interface TitleDetail extends TitleCard {
  /** Есть хотя бы одно видео. У недоступного versions пуст, target — null */
  available: boolean
  nativeTitle?: string | null
  tagline?: string | null
  endYear?: number | null
  status?: string | null
  countries: string[]
  studios: string[]
  target?: PlayTarget | null
  seasons: Season[]
  /** Версии того, что запустит главная кнопка: для строки «Озвучка | Субтитры | Версия» */
  versions: Version[]
  /** Что будет выбрано с учётом настроек */
  selection: Selection
  prefs: TitlePrefs
  cast: Person[]
  crew: Person[]
  /** Порядок просмотра франшизы; пусто, если тайтл один */
  franchise: { titleId: string, title: string, year?: number | null, relation?: string | null, backdrop?: ImageUrl | null, current: boolean, watched: boolean, available: boolean }[]
  externalIds: { tmdb?: number | null, imdb?: string | null, anilist?: number | null, tvmaze?: number | null }
  /** Своя заявка; загрузчику — и чужая, пока ждёт решения */
  request?: TitleRequest | null
  /** Сервер сам ищет недостающее; у зрителя всегда null */
  follow?: Follow | null
  tags?: string[]
  extras?: Extra[]
  trailers?: Trailer[]
  ratings?: ScoreFrom[]
  /** Поле → поставщик описания; только админу */
  sources?: Record<string, string> | null
}
export interface Extra { id: string, kind: 'trailer' | 'behind' | 'deleted' | 'featurette' | 'interview' | 'short' | 'other', title: string, durationMs?: number | null, still?: ImageUrl | null }
/** local — id бонуса, играет наш плеер; youtube — открывается по нажатию в новой вкладке */
export interface Trailer { name: string, source: 'local' | 'youtube', id: string, lang?: string | null }
export interface ScoreFrom { source: string, name: string, value: number, max: number, votes?: number | null, url?: string | null, icon?: string | null }
export interface Selection { versionId?: string | null, audioTrackId?: string | null, subtitleTrackId?: string | null }

/** GET /api/titles/{id}/episodes?season=2 → Episode[]
 *  GET /api/titles/{id}/similar → TitleCard[]
 *  GET /api/titles/{id}/versions?episode={episodeId} → { versions: Version[], selection: Selection }
 *  PUT /api/titles/{id}/prefs TitlePrefs (частично) → TitlePrefs
 *  PUT | DELETE /api/titles/{id}/list → 204
 *  PUT /api/titles/{id}/rating { value: -1|0|1 } → 204
 *  PUT /api/titles/{id}/watched { watched: boolean, season?: number, episodeId?: string } → 204
 *  DELETE /api/continue/{titleId} → 204 — убрать из «Продолжить» */

// ─── Воспроизведение ───

export type Quality = 'original' | '1080' | '720' | '480'

/** Что умеет клиент. Строки кодеков — как их зовёт ffprobe */
export interface ClientCaps {
  platform: 'web' | 'ios' | 'ipados' | 'macos' | 'tvos' | 'visionos' | 'android' | 'androidtv' | 'quest' | 'windows'
  video: string[] // h264, hevc, av1, vp9
  audio: string[] // aac, ac3, eac3, mp3, opus, flac, alac
  containers: string[] // mp4, webm — для прямого воспроизведения
  hdr: boolean
  maxHeight?: number | null
  maxChannels?: number | null
  /** Умеет ли клиент рисовать ASS сам */
  ass: boolean
}

/** POST /api/playback. Файл из раздачи ждёт участников: до 40 секунд. 503 torrent_slow — начало файла ещё не пришло:
 *  скачанное не пропадает, и такой же запрос продолжит ждать */
export interface PlaybackRequest {
  titleId: string
  episodeId?: string | null
  versionId?: string | null
  /** Раздача, которую только что выбрали (Download.id): играет её файл. С versionId не нужна */
  releaseId?: string | null
  audioTrackId?: string | null
  /** null — без субтитров; нет поля — по настройкам */
  subtitleTrackId?: string | null
  quality?: Quality | null
  /** Трейлер или бонус вместо самого тайтла */
  extraId?: string | null
  caps: ClientCaps
}

export interface Marker {
  id: string
  type: MarkerType
  startMs: number
  endMs: number
  /** 0…1; автопропуск — от 0.8 или проверенные */
  confidence: number
  verified: boolean
  source: 'chapters' | 'audio' | 'black' | 'manual'
}

export interface PlaybackSession {
  /** Играет озвучка, которую человек выбрал основной для этого тайтла */
  audioKept?: boolean
  id: string
  title: TitleCard
  episode?: Episode | null
  next?: Episode | null
  prev?: Episode | null
  mode: 'direct' | 'hls'
  /** direct — файл с Range; hls — master.m3u8. Адрес содержит ключ сессии, заголовки не нужны */
  url: string
  /** Что делает сервер: { video: 'copy', audio: 'transcode', reason: 'DTS не поддерживается браузером' } */
  decision: { video: 'direct' | 'copy' | 'transcode', audio: 'direct' | 'copy' | 'transcode', reason?: string | null }
  quality: Quality
  /** Доступные варианты качества для меню */
  qualities: Quality[]
  durationMs: number
  /** С какого места начать */
  positionMs: number
  version: Version
  versions: Version[]
  /** Включён плагин с субтитрами, и у человека есть право загружать: можно искать через GET /versions/{id}/subtitles/find */
  findSubtitles?: boolean
  /** В HLS порядок EXT-X-MEDIA совпадает с version.audio, NAME = id дорожки */
  selection: Selection
  subtitles: (SubtitleTrack & {
    /** WebVTT — есть у всех текстовых */
    vttUrl?: string | null
    /** Исходный ASS */
    assUrl?: string | null
    /** Файл ещё качается, субтитры отдаются кусками: к адресам добавляется `?part=N`, N = floor(позиция / partMs).
     *  Время внутри — от начала файла. Реплики на стыках повторяются. null — один файл целиком */
    partMs?: number | null
  })[]
  /** Файл лежит в раздаче: сегмент может готовиться до полутора минут */
  streaming: boolean
  fonts: string[]
  /** Субтитры впечатаны в кадр (графические) */
  burnedSubtitleId?: string | null
  markers: Marker[]
  chapters?: Chapter[]
  /** Играет трейлер или бонус: место не запоминается, соседних серий нет */
  extra?: Pick<Extra, 'id' | 'title' | 'kind'> | null
  skip: Settings['skip']
  /** Превью над таймлайном: спрайты columns×rows кадров по intervalMs; {n} в url — номер спрайта с 0.
   *  Файл ещё качается — 1×1: кадр снимается по вопросу, в нескачанном месте это секунды или 503 */
  storyboard?: { url: string, width: number, height: number, columns: number, rows: number, intervalMs: number, count: number } | null
}

// ─── Скачивание для просмотра без сети: только приложения, на сайте его нет ───
/** Всё — по входу в заголовке: ключа в адресе нет. Кому можно — Me.offline, остальным 403.
 *  POST /api/offline/options OfflineOrder → OfflineOptions
 *  POST /api/offline OfflineOrder → OfflineCopy с session; та же просьба ещё раз — та же копия, другое качество заменяет её.
 *    409 offline_torrent — на сервере видео ещё нет целиком; offline_many — ждут уже 10; transcode_off — пришлось бы перекодировать
 *  GET /api/offline → OfflineCopy[]; GET /api/offline/{id}; DELETE /api/offline/{id} — забрали или передумали
 *  GET /api/offline/{id}/file — MP4 с Range и If-Range; ещё готовится — ждёт до 25 с и 503; не вышло — 409 offline_failed
 *  POST /api/offline/sync { items: OfflineSeen[] } → OfflineNow[] в том же порядке: свежее место побеждает */
export interface OfflineOrder {
  titleId: string
  episodeId?: string | null
  /** Дорожка другой серии тоже годится: подберётся такая же */
  audioTrackId?: string | null
  quality?: Quality
  caps: ClientCaps
}
export interface OfflineOptions {
  audio: AudioTrack[]
  audioTrackId: string | null
  /** От большего к меньшему; размер — оценка */
  qualities: { quality: Quality, height: number, sizeBytes: number }[]
  durationMs: number
}
export interface OfflineCopy {
  id: string
  titleId: string
  episodeId: string | null
  state: 'queued' | 'preparing' | 'ready' | 'failed'
  progress: number | null
  /** Пока не готово — оценка */
  sizeBytes: number
  /** Только в ответе на POST: то, что плеер спросил бы у сервера. Адреса ведут в /api/offline/{id}, озвучка одна */
  session?: PlaybackSession
}
export interface OfflineSeen {
  titleId: string
  episodeId?: string | null
  /** Просмотр без сети. agoMs — как давно: часам устройства веры нет; logId — чтобы повтор не удвоил историю */
  place?: { positionMs: number, durationMs: number, watched: boolean, agoMs: number, versionId: string, logId: string, watchedMs: number, platform: string } | null
}
/** closed — тайтл больше не открыт человеку: копию пора убрать */
export interface OfflineNow { titleId: string, episodeId: string | null, closed: boolean, positionMs?: number, watched?: boolean, agoMs?: number }

export interface Chapter { startMs: number, title?: string | null, image?: ImageUrl | null }

/** GET /api/playback/{id}/torrent — для подписи при буферизации; 404 — файл не из раздачи.
 *  GET /api/titles/{id}/torrent?episode= — то же, пока сеанса ещё нет */
export interface TorrentStatus { peers: number, downBps: number, doneBytes: number, sizeBytes: number, complete: boolean }

/** POST /api/playback/{id}/progress — раз в 10 с, на паузе, перемотке и выходе → 204
 *  { positionMs, state: 'playing' | 'paused' | 'ended', audioTrackId?, subtitleTrackId? }
 *  Выбор дорожек запоминается для тайтла.
 *  DELETE /api/playback/{id} → 204 (sendBeacon: POST /api/playback/{id}/stop { positionMs })
 *  PUT /api/versions/{versionId}/audio-offset { audioTrackId, offsetMs } → 204 — сдвиг внешней озвучки, админ;
 *     после смены начать сессию заново
 *  PUT /api/versions/{versionId}/subtitle-offset { trackId, ms } → 204 — сдвиг субтитров, для себя
 *  POST /api/versions/{versionId}/subtitles?lang=&title= — тело: файл srt, ass или vtt до 5 МБ → SubtitleTrack, загрузчик
 *  PUT /api/versions/{versionId}/markers { markers: { type, startMs, endMs }[] } → Marker[] — ручные отметки, админ */

// ─── Активность ───

/** GET /api/stats?period=month|year|all&tz=Europe/Berlin — дни и часы по поясу зрителя */
export interface Stats {
  watchedMs: number
  movies: number
  episodes: number
  titles: number
  streakDays: number
  /** По дням (month) или месяцам (year, all) */
  timeline: { label: string, date: string, ms: number }[]
  genres: { name: string, ms: number }[]
  /** 7×24, понедельник первый */
  hours: number[][]
  top: { title: TitleCard, ms: number }[]
}
/** GET /api/history?cursor= → Page<HistoryItem>
 *  DELETE /api/history/{id} → 204 */
export interface HistoryItem { id: string, title: TitleCard, episode?: Episode | null, watchedMs: number, startedAt: string, completed: boolean }

// ─── Вне библиотеки: поиск и витрина ───

/** GET /api/discover?q= → { items: DiscoverItem[] } — без тех, у кого уже есть что смотреть
 *  POST /api/discover { provider, id, kind, anime } → { id } — завести тайтл с описанием, постером и сезонами */
export interface DiscoverItem {
  provider: string
  id: number
  kind: Kind
  anime: boolean
  title: string
  originalTitle: string | null
  year: number | null
  overview: string | null
  posterUrl: string | null
  backdropUrl: string | null
  rating: number | null
  genres: string[]
  /** Такой тайтл уже заведён на сервере */
  titleId: string | null
  logo?: ImageUrl | null
  /** На сервере есть что смотреть: titleId задан. Поиск таких не показывает, витрина — показывает */
  available: boolean
  /** «Потому что вам понравилось: …» */
  reason: string | null
}

export type Section = 'all' | 'movies' | 'series' | 'anime'
/** more — у полки есть своя страница /explore/{id} */
export interface ExploreShelf { id: string, title: string, /** значок плагина у полок plugin:<key> */ icon?: string | null, reason: string | null, items: DiscoverItem[], more: boolean }
export interface Brand { id: string, name: string, logoUrl: string | null }
/** GET /api/explore?section= — enabled=false: нет ключа TMDB, полок может быть меньше */
export interface Explore { enabled: boolean, spotlight: DiscoverItem[], shelves: ExploreShelf[], brands: Brand[] }
/** GET /api/explore/{id}?section=&page=1&genres=&withoutGenres=&yearFrom=&yearTo=&minRating=&country=JP&minutesFrom=&minutesTo=
 *    &status=continuing|ended&unseen=true&studio=<id студии, только у all>&sort=popular|rating|new&kind=movie|series|anime
 *  genre= и year= — то же одним значением, для прежних приложений. С status фильмов в ответе нет.
 *  id — полка, студия или all: весь каталог раздела. Листать по pages: на странице бывает от 0 до 40 тайтлов.
 *  У for-you, because и series-whole жанр, год и сортировка не действуют; because — 404, если похожего не на что искать
 *  GET /api/explore/genres?section= → { id: string, name: string }[]
 *  total — сколько нашёл провайдер: часть потом уходит (возраст, «не смотрел»), поэтому «около»; null — не знает */
export interface ExplorePage { title: string, items: DiscoverItem[], page: number, pages: number, total?: number | null }
/** GET /api/explore/filters?section= — чем можно отобрать каталог раздела; пусто или false — нечем, и поля не показываем */
export interface ExploreFields { genres: { id: string, name: string }[], /** ISO 3166, ещё SU */ countries: string[], status: boolean }

/** Своя полка: сохранённый отбор. query — параметры GET /api/titles (server) или /api/explore/all (all) без раздела.
 *  GET /api/shelves → OwnShelf[]; POST { title, section, source, query, home? } → OwnShelf, не больше 20 на человека
 *  PATCH /api/shelves/{id} { title?, query?, home? } → OwnShelf; DELETE → 204; PUT /api/shelves/order { ids } → 204
 *  GET /api/shelves/rows?on=home|movies|series|anime → OwnRow[]: полки с тем, что подходит сейчас.
 *  В HomeSettings.sections такая полка — own:<id> */
export interface OwnShelf { id: string, title: string, section: Exclude<Section, 'all'>, source: 'all' | 'server', query: string, home: boolean }
export interface OwnRow { shelf: OwnShelf, /** у source=server — TitleCard */ items: (TitleCard | DiscoverItem)[], more: boolean }

/** GET /api/titles/{id}/releases?season=&episode= — отобрано по названию, лучшие сверху, без дублей */
export interface TitleReleases {
  items: TitleRelease[]
  failed: { indexer: string, error: string }[]
  /** Сколько источников включено; 0 — источники не настроены */
  indexers: number
}

// ─── Подборки ───

/** GET /api/collections?title={id} — has: есть ли в подборке этот тайтл; POST { title, shared? } → Collection
 *  GET /api/collections/{id} → CollectionDetail; PATCH { title?, shared?, order?: id[] }; DELETE → 204
 *  PUT | DELETE /api/collections/{id}/titles/{titleId} → 204. Меняет владелец, общую — ещё и админ */
export interface Collection { id: string, title: string, shared: boolean, mine: boolean, count: number, posters: ImageUrl[], has?: boolean }
export interface CollectionDetail extends Collection { items: TitleCard[] }

// ─── Плейлисты и очередь ───

/** GET|POST /api/playlists { title, description?, shared?, items? }, GET /{id} → PlaylistDetail,
 *  PATCH { title?, description?, shared?, editorIds? }, DELETE; POST /{id}/items PlaylistAdd[]; PUT /{id}/order key[];
 *  DELETE /{id}/items/{key}. GET /api/playlists/people → { id, name }[] — кого можно позвать править */
export interface Playlist { id: string, title: string, description?: string | null, mine: boolean, canEdit?: boolean, shared: boolean, editors: { id: string, name: string }[], count: number, durationMs: number, posters: ImageUrl[] }
export interface PlaylistItem { key: string, titleId: string, episodeId?: string | null, name: string, note?: string | null, still?: ImageUrl | null, durationMs?: number | null, positionMs: number, watched: boolean, available: boolean }
export interface PlaylistDetail extends Playlist { items: PlaylistItem[] }
export type PlaylistAdd = { titleId: string } | { episodeId: string } | { season: { titleId: string, number: number } }
/** POST /api/queue { from } → PlaylistItem[]; очередь держит клиент */
export interface QueueFrom { titleId?: string, season?: number, playlistId?: string, collectionId?: string, shuffle?: boolean }

// ─── Пульт: «Играть на…» ───

/** GET /api/devices/players — свои открытые сейчас устройства; POST /api/devices/{id}/command DeviceCommand → 204 */
export interface PlayerDevice { id: string, name: string, platform: string, current: boolean, playing: { titleId: string, title: string, positionMs: number, durationMs: number, paused: boolean } | null }
export interface DeviceCommand {
  /** play с titleId — открыть и играть, без него — продолжить */
  type: 'play' | 'pause' | 'seek' | 'stop' | 'volume' | 'message' | 'open'
  titleId?: string
  episodeId?: string | null
  positionMs?: number
  /** 0…1 */
  volume?: number
  text?: string
}
/** WebSocket /api/me/live — окно, которым можно управлять с пульта. WebSocket /api/me/changes — для приложений: только settings, title
 *  и access, в списке пульта такое устройство не появляется; старый сервер отвечает 404.
 *  settings — человек поменял настройки, в том числе здесь: приходят целиком. title — поменял озвучку или другой выбор у тайтла */
export type LiveHear = { type: 'settings', settings: Settings } | { type: 'title', titleId: string } | { type: 'command', command: DeviceCommand, from: string } | { type: 'notice', notice: Notice } | { type: 'access', code: string, message: string }

// ─── Живой поиск: SSE ───

/** GET /api/titles/{id}/releases/live?season=&episode=, /api/releases/live?q= — T = TitleRelease;
 *  GET /api/discover/live?q= — T = DiscoverItem. Обрыв клиентом отменяет работу */
/** GET /api/titles/{id}/releases/look?season=&episode= — T = TitleRelease. Сразу после поиска: сервер заглядывает внутрь
 *  лучших раздач. look — сколько осмотрено; items — та же раздача (id прежний) с тем, что внутри на самом деле, у негодной
 *  есть rejected; end — новый порядок и лучшая. Старый сервер отвечает 404 */
/** offline — источник ходит через домашнего агента, а тот не на связи */
export type SourceState = 'done' | 'slow' | 'failed' | 'resting' | 'offline' | /** нужен свой аккаунт в плагине */ 'account'
export type LiveEvent<T> =
  | { event: 'start', data: { sources: { id: string, name: string, icon?: string | null }[] } }
  | { event: 'items', data: { source: string, items: T[], tookMs: number } }
  | { event: 'source', data: { id: string, state: SourceState, count: number, tookMs: number, error?: string | null } }
  | { event: 'look', data: { done: number, total: number } }
  | { event: 'end', data: { total: number, /** лучшая из всех и порядок сервера — номера; решают, когда ответили все */ best?: string | null, order?: string[] } }

// ─── Правка описания (роль admin) ───

/** GET /api/admin/titles/{id}/edit. PATCH /api/admin/titles/{id} — любые из полей: присланное закрепляется,
 *  unlock: string[] снимает. PATCH /api/admin/episodes/{id} { title?, overview?, airDate?, season?, number? } */
export interface TitleEdit {
  title: string
  originalTitle: string | null
  nativeTitle: string | null
  sortTitle: string | null
  tagline: string | null
  overview: string | null
  year: number | null
  endYear: number | null
  releaseDate: string | null
  rating: number | null
  ageRating: string | null
  status: string | null
  genres: string[]
  tags: string[]
  studios: string[]
  countries: string[]
  anime: boolean
  people: { name: string, job: string, role: string | null }[]
  externalIds: Record<string, string>
  images: Record<ImageKind, ImageUrl | null>
  /** Имена полей; картинки — images.poster */
  locked: string[]
}
export type ImageKind = 'poster' | 'backdrop' | 'logo'
/** GET /api/admin/titles/{id}/images?kind= → ImageOffer[]; PUT …/images/{kind} { url } или сам файл; DELETE — вернуть из источника */
export interface ImageOffer { url: string, width: number, height: number, lang?: string | null, rating?: number | null, source: string }

// ─── Смотреть вместе ───

/** GET /api/rooms → Room[] — открытые сейчас; POST { titleId, episodeId? } → Room; GET /api/rooms/{id}, 404 — закрыта; DELETE — закрыть, создатель */
export interface Room {
  id: string
  title: TitleCard
  episode: Episode | null
  host: { id: string, name: string }
  people: { id: string, name: string, avatarUrl?: string | null, ready: boolean }[]
  state: 'playing' | 'paused'
  positionMs: number
  /** Время сервера, на которое верна позиция */
  at: string
  /** Озвучка, выбранная для всех; субтитры у каждого свои. id — дорожка той версии, где выбирали */
  audio?: RoomAudio | null
  /** Скорость на всех, 0,5–2; позиция между состояниями идёт с ней */
  rate: number
  /** id того, кто её выбрал */
  rateBy?: string | null
}
export interface RoomAudio { id: string, lang: string | null, studio: string | null, dubType: DubType, /** имя выбравшего */ by: string }
/** WebSocket /api/rooms/{id}/live. Кто-то не готов — сервер ставит всех на паузу и ждёт до 15 с */
export type RoomSay =
  | { type: 'play' | 'pause' | 'seek', positionMs: number }
  | { type: 'ready', ready: boolean }
  | { type: 'episode', episodeId: string }
  | { type: 'audio', audioTrackId: string }
  | { type: 'rate', rate: number }
  | { type: 'chat', text: string }
  | { type: 'react', emoji: string }
  | { type: 'sticker', sticker: string, x: number, y: number, size: number, /** поворот по часовой, градусы; нет — человек не поворачивал */ angle?: number }
  /** Гифка: адрес картинки ровно такой, каким его дал KLIPY; чужие адреса сервер не передаёт */
  | { type: 'gif', gif: { url: string, name: string, width: number, height: number, /** клип: адрес видео */ clip?: string, /** звук поверх гифки: id мема, чей он */ voice?: string }, x: number, y: number, size: number, angle?: number }
  | { type: 'ping', t: number }
/** Сообщение чата комнаты: до 500 символов, нигде не хранится, вошедший видит последние сто */
export interface RoomLine { id: string, by: string, name: string, avatarUrl?: string | null, text: string, at: string }
/** chat — новые сообщения, а сразу после подключения — все прежние; hush — писали слишком часто, text не отправлен */
export type RoomHear =
  | { type: 'room', room: Room }
  | { type: 'pong', t: number, now: string | number }
  | { type: 'chat', messages: RoomLine[] }
  | { type: 'react', by: string, emoji: string }
  | ({ type: 'sticker' } & StickerThrow)
  | { type: 'hush', text: string }

// ─── Стикеры на экран ───

/** Мем: встроенный рисунок (id — имя, картинка /stickers/{id}.png), эмодзи (id — он сам, картинки нет), свой (id — uuid)
 *  или гифка (id и imageUrl — адрес у KLIPY, грузится прямо оттуда, без входа).
 *  GET /api/stickers — свои и друзей, со звуком впереди; POST /api/stickers?name=&from= — картинка (png, jpg, webp, gif до 4 МБ)
 *  или видео (mp4, mov, webm до 50 МБ: остаются десять секунд, начиная с from миллисекунд) в теле → Sticker;
 *  POST и DELETE /api/stickers/{id}/sound — звук в теле (до 20 МБ), остаются шесть секунд, начиная с ?from= миллисекунд, &icon=&color= — значок;
 *  ?like={id} — взять готовый звук вместо тела. Вместо id — имя встроенного рисунка: получится новый свой мем (&name=).
 *  PATCH /api/stickers/{id} {name?, icon?, color?}; DELETE /api/stickers/{id} — свой */
export interface Sticker { id: string, name: string, imageUrl?: string | null, soundUrl?: string | null, soundIcon?: string | null, soundColor?: string | null, /** видео со звуком: клип KLIPY или своё, открывается без входа; imageUrl — его немая картинка */ clipUrl?: string | null, width: number, height: number, mine: boolean, by?: string | null }
/** Брошенный мем. x, y — его середина, size — ширина; всё в долях картинки фильма. angle нет — клиент наклоняет чуть-чуть сам. Не чаще шести за шесть секунд */
export interface StickerThrow { /** сколько висеть, мс: считает сам клиент */ life?: number, id: string, by: string, name: string, sticker: Sticker, x: number, y: number, size: number, angle?: number }

/** GET /api/gifs — где искать гифки, null — ключа KLIPY нет. Ищет и показывает их сам клиент: так требует служба.
 *  {api}/{gifs|stickers|clips}/{search?q=|trending}?page=&per_page=&customer_id={who}&content_filter={filter}; POST {api}/{gifs|stickers|clips}/share/{slug} — когда бросили */
export interface GifAccess { api: string, who: string, filter: 'medium' | 'high' }

// ─── Друзья ───

/** Приглашения и люди, которых на этом сервере нет: id годится для PUT и DELETE /api/friends/{id} */
export interface FriendBrief { id: string, name: string, avatarUrl?: string | null, since: string }
export interface Friend extends FriendBrief {
  /** Открыт ли ему этот сервер */
  here: boolean
  /** Дальше — пусто, если человек это скрыл (Settings.friendsSee) */
  online: boolean
  lastSeenAt?: string | null
  /** roomId — смотрит в комнате, куда можно войти */
  watching?: { title: TitleCard, episode?: string | null, roomId?: string | null } | null
}
/** GET /api/friends. Список общий с провайдером входа, если тот его ведёт: shared — on; login — нужно войти заново и
 *  разрешить доступ; down — провайдер не отвечает; off — друзья только здесь. link — личная ссылка «добавить в друзья».
 *  PUT /api/friends/{id} → { relation: 'friend' | 'outgoing' } — позвать или принять; DELETE — убрать, отклонить, отозвать.
 *  POST /api/friends/{id}/advice { titleId, note? } → 204, 409 friend_closed — другу это не открыто.
 *  POST /api/rooms/{id}/invite { userId } → 204 — позвать друга в комнату, где сам сидишь */
export interface FriendsView {
  shared: 'on' | 'login' | 'down' | 'off'
  provider?: string | null
  link?: string | null
  friends: Friend[]
  /** Друзья от провайдера, которых на этом сервере нет */
  away: FriendBrief[]
  incoming: FriendBrief[]
  outgoing: FriendBrief[]
}
/** GET /api/friends/search?q= — люди сервера по имени, от двух букв */
export interface FoundPerson { id: string, name: string, avatarUrl?: string | null, relation: 'none' | 'friend' | 'incoming' | 'outgoing' }
/** GET /api/friends/{id}; open: false — человек скрыл, что смотрит */
export interface FriendPage { friend: Friend, open: boolean, recent: TitleCard[], loved: TitleCard[] }
/** GET /api/titles/{id}/friends — кто из друзей смотрел; last — последняя открытая серия */
export interface TitleFriend { id: string, name: string, avatarUrl?: string | null, state: 'watched' | 'watching' | 'planned', last?: { season: number, number: number } | null, liked: number, /** 1–10 */ score?: number | null }
/** Показывать друзьям, что я в сети, что смотрю и что посмотрел; по умолчанию да */
export interface Settings { friendsSee?: boolean }
/** «Сообщить о проблеме» уходит и разработчикам, а не только администратору. Старый сервер этого не отдаёт */
export interface Settings { shareProblems?: boolean }
export interface ServerSettings { /** То же для всех на сервере */ problemsToDevelopers?: boolean, /** Ошибки программы уходят разработчикам сами */ errorsToDevelopers?: boolean, /** Вместе с адресом сервера */ addressToDevelopers?: boolean }

// ─── Уведомления ───

/** friend, invite, advice — от друзей, released — фильм, о котором просили сказать, вышел: вебхукам они не достаются */
export type NoticeKind = 'episode' | 'available' | 'request' | 'approved' | 'declined' | 'problem' | 'friend' | 'invite' | 'advice' | 'released' | 'report'
/** GET /api/notifications → { unread, items: Notice[] }; POST /api/notifications/read { ids? } — без ids прочитано всё */
export interface Notice { id: string, kind: NoticeKind, title: string, text: string, /** страница сайта */ href: string, image: ImageUrl | null, at: string, read: boolean }
/** GET|POST /api/admin/webhooks, PATCH|DELETE /{id}, POST /{id}/test → { ok, error? }.
 *  url туда — полный адрес, обратно — только узел сайта: адрес бывает секретом */
export interface Webhook { id: string, name: string, url: string, format: 'json' | 'discord' | 'telegram', chatId?: string | null, events: NoticeKind[], enabled: boolean, lastError?: string | null }

// ─── Уведомления на устройства ───

/** off — виды, о которых не сообщать на устройства; quiet — когда молчать: часы ЧЧ:ММ в поясе человека, offset — его разница с Гринвичем в минутах.
 *  В самом колокольчике остаётся всё */
export interface NotifySettings { off: string[], quiet: { from: string, to: string, zone: string, offset: number } | null }
export interface Settings { notify?: Partial<NotifySettings> }
/** Устройство — это вход: вышли на нём, и уведомления кончились. error — почему последнее не дошло */
export interface PushDevice { id: string, name: string, platform: string, current: boolean, lastSeenAt: string, error: string | null }
/** GET /api/me/push; key — открытый ключ VAPID (base64url), apple — администратор вставил ключ Apple, и приложениям есть куда писать.
 *  PUT /api/me/push { web: PushSubscription.toJSON() } | { apple: { token, topic } } — включить на этом входе; язык — из Accept-Language.
 *  renew: true — только обновить адрес: 404, если уведомления здесь уже выключили. DELETE /api/me/push/{id}; POST /api/me/push/test → { ok, error? } */
export interface PushState { key: string, apple: boolean, devices: PushDevice[] }
/** GET /api/admin/push — на скольких устройствах включено; key — ключ Apple, сам он обратно не отдаётся.
 *  PUT /api/admin/push/apple { key: текст .p8, keyId, teamId }; DELETE — убрать */
export interface PushAdmin { web: number, apple: number, key: { keyId: string, teamId: string, error: string | null } | null }

// ─── Слежение, заявки, календарь ───

/** all — всё, что вышло и выйдет; future — только новое; missing — только то, чего не хватает сейчас; season — один сезон */
export type FollowMode = 'all' | 'future' | 'missing' | 'season'
/** download — в медиатеку; watch — открыть для просмотра, не скачивая */
export type FollowAction = 'download' | 'watch'
/** GET /api/titles/{id}/follow → Follow | null; PUT FollowBody → Follow; DELETE → 204 (роль downloader)
 *  POST /api/titles/{id}/follow/search → { taken: string[], message: string } — искать прямо сейчас */
export interface Follow {
  mode: FollowMode
  season?: number | null
  /** Все отслеживаемые сезоны: выбранный и добавленные заявками. Пусто — весь тайтл */
  seasons: number[]
  action: FollowAction
  profileId?: string | null
  checkedAt?: string | null
  nextAt?: string | null
  /** Чем кончился последний поиск, словами */
  lastResult?: string | null
  /** Сколько вышедших серий (у фильма — 1) ещё не найдено */
  missing: number
}
export interface FollowBody { mode: FollowMode, season?: number, action: FollowAction, profileId?: string }

/** POST /api/requests { titleId, seasons?, note? } → TitleRequest
 *  GET /api/requests?state= → TitleRequest[] — свои, у загрузчика и админа все
 *  POST /api/requests/{id}/approve { action, profileId? } — заводит слежение; POST /{id}/decline { reason? }; DELETE — отменить свою */
export interface TitleRequest {
  id: string
  title: TitleCard
  user: { id: string, name: string, avatarUrl?: string | null }
  /** Пусто — все сезоны */
  seasons?: number[] | null
  note?: string | null
  state: 'pending' | 'approved' | 'declined' | 'available'
  reason?: string | null
  createdAt: string
}

/** GET /api/calendar?from=2026-12-21&to=2026-12-27 → CalendarItem[] */
export interface CalendarItem { date: string, title: TitleCard, episode?: Episode | null, state: 'available' | 'missing' | 'upcoming', followed: boolean }
export interface EpisodePlace { season: number, episode: number, title?: string | null, date?: string | null }
/** GET /api/watching?section=series|anime|all → MyShow[]: сериалы, которые человек смотрит. Сперва то, что можно включить, потом то, чего
 *  на сервере ещё нет, потом то, чего ждём, — по дате. Закончившихся и досмотренных нет; спецвыпуски не в счёт */
export interface MyShow {
  title: TitleCard
  /** Сколько вышло и не просмотрено; ready — сколько из них есть на сервере */
  left: number
  ready: number
  /** Что включит кнопка; null — включать нечего */
  target: PlayTarget | null
  still?: ImageUrl | null
  /** Первая вышедшая и не просмотренная, которой на сервере нет */
  absent: EpisodePlace | null
  /** Ближайшая ещё не вышедшая; null — дата неизвестна или ждать нечего */
  next: EpisodePlace | null
}
/** GET /api/missing → MissingItem[] (роль downloader); у фильма episodes пуст */
export interface MissingItem { title: TitleCard, episodes: Episode[], follow?: Follow | null }

// ─── Загрузки (роль downloader; finder видит только своё и заводит только `release:…` с keep: false и titleId) ───

export interface DownloadFile { index: number, path: string, sizeBytes: number, selected: boolean, video: boolean, doneBytes: number }
/** GET /api/downloads → Download[]
 *  POST /api/downloads/inspect { source } → { name, infoHash, files: DownloadFile[] } (magnet, http(s)-адрес .torrent или base64 .torrent)
 *  POST /api/downloads DownloadRequest → Download
 *  POST /api/downloads/{id}/pause | /resume → 204; DELETE /api/downloads/{id} → 204 (недокачанное и просмотр уходят всегда,
 *    ?files=true — ещё и файлы, которые она положила в медиатеку; 403, если removable = false)
 *  POST /api/downloads/{id}/keep → 204 — из «смотреть» в «скачать целиком»
 *  POST /api/downloads/{id}/block → 204 — убрать и больше не брать эту раздачу */
export interface Download {
  id: string
  name: string
  /** watch — открыта для просмотра: качается только то, что смотрят */
  state: 'metadata' | 'queued' | 'downloading' | 'watch' | 'paused' | 'importing' | 'done' | 'error'
  /** false — только просмотр */
  keep: boolean
  /** Раздачу выбрало слежение */
  followed: boolean
  /** Файлы, которые она положила в медиатеку, можно удалить вместе с ней */
  removable: boolean
  error?: string | null
  sizeBytes: number
  /** У watch — сколько сейчас занято на диске */
  doneBytes: number
  downBps: number
  upBps: number
  peers: number
  etaMs?: number | null
  libraryId: string
  libraryName: string
  titleId?: string | null
  files: DownloadFile[]
  addedAt: string
}
export interface DownloadRequest {
  source: string
  /** Нет — сервер подберёт медиатеку сам */
  libraryId?: string
  files?: number[]
  /** По умолчанию true — скачать целиком */
  keep?: boolean
  /** Тайтл, со страницы которого пришли: файлы привяжутся к нему */
  titleId?: string
  season?: number
  /** Серия, ради которой открывают: сервер начнёт с её файла */
  episode?: number
}
/** GET /api/releases?q=&kind=movie|series&season=&episode= → { items: Release[], failed: { indexer: string, error: string, code?: 'agent_offline' }[] } */
export interface Release {
  id: string
  title: string
  indexer: string
  sizeBytes: number
  seeders?: number | null
  leechers?: number | null
  publishedAt?: string | null
  height?: number | null
  /** Высота не названа, но по виду записи это обычное, не HD, качество */
  sd?: boolean
  /** Откуда запись: BDRip, WEB-DL, DVDRip… */
  rip?: string | null
  hdr?: 'dv' | 'hdr10+' | 'hdr10' | 'hlg' | null
  codec?: string | null
  /** Лучший из переводов */
  voice?: 'dub' | 'multi' | 'two' | 'single' | 'author' | null
  /** Есть звук оригинала */
  original?: boolean
  /** Языки звука */
  langs: string[]
  /** Языки субтитров, если названы */
  subs?: string[]
  studios: string[]
  /** Передаётся в source при создании загрузки */
  source: string
  /** Сервер заглянул внутрь: качество, языки и студии выше — уже по файлу, а не по названию */
  inside?: Inside | null
}
/** Что внутри раздачи. checked — прочитан заголовок файла; silent — раздающие не откликнулись; остальное — смотреть нечего */
export interface Inside {
  state: 'checked' | 'silent' | 'broken' | 'disc' | 'archive' | 'program' | 'empty'
  /** MKV, MP4, AVI, TS */
  container?: string | null
  width?: number | null
  height?: number | null
  codec?: string | null
  hdr?: Release['hdr']
  bitrate?: number | null
  audio: InsideSound[]
  subs: InsideText[]
  /** Сколько видео в раздаче */
  files: number
  /** Через сколько откликнулись раздающие и прочиталось начало */
  answeredMs?: number | null
  readMs?: number | null
}
export interface InsideSound {
  lang?: string | null
  /** Подпись дорожки в файле */
  name?: string | null
  studio?: string | null
  voice?: 'dub' | 'multi' | 'two' | 'single' | 'author' | 'original' | null
  channels: number
  codec?: string | null
  /** Отдельным файлом рядом с видео */
  outer: boolean
}
export interface InsideText { lang?: string | null, name?: string | null, /** только надписи */ forced: boolean, outer: boolean }
export interface TitleRelease extends Release {
  seasons: number[]
  episodes: { from: number, to: number } | null
  /** Чем больше, тем лучше: порядок, пока источники ещё отвечают */
  score?: number
  /** Не больше одной на список */
  recommended: boolean
  /** Почему сервер такую не взял бы: в ручном поиске и после осмотра */
  rejected?: string | null
}

/** GET /api/admin/titles/{id}/releases?q=&season=&episode= (роль admin) — ручной поиск. Без q — запросы сервера */
export interface ManualReleases extends TitleReleases {
  /** Вместе с отброшенными: человек взять их может */
  items: TitleRelease[]
  /** Что спросили у источников */
  queries: string[]
}

// ─── Управление (роль admin) ───

/** Какую раздачу брать. GET|POST /api/admin/profiles, PATCH|DELETE /{id} */
export interface QualityProfile {
  id: string
  name: string
  isDefault: boolean
  /** По убыванию желания: [1080, 720] */
  heights: number[]
  /** До какой высоты заменять уже скачанное; null — не заменять */
  upgradeTo: number | null
  /** Пусто — любые, кроме записи с экрана */
  sources: ReleaseSource[]
  /** Желаемые озвучки по порядку */
  langs: string[]
  studioIds: string[]
  /** Без нужной озвучки не брать */
  requireLang: boolean
  /** Пусто — всё равно */
  codecs: string[]
  minSeeders: number
  maxGbPerHour: number | null
  words: { require: string[], ban: string[], prefer: string[] }
}
export type ReleaseSource = 'bluray' | 'web' | 'hdtv' | 'dvd'
/** GET /api/admin/blocklist → BlockedRelease[]; DELETE /api/admin/blocklist/{id} → 204, без id — весь список */
export interface BlockedRelease { id: string, name: string, reason?: string | null, at: string }
/** GET /api/admin/history?titleId= → SearchEvent[] — почему сервер взял или не взял раздачу */
export interface SearchEvent { at: string, kind: 'found' | 'taken' | 'failed' | 'upgraded' | 'blocked', title: string, release: string, indexer: string, reason: string }

/** GET /api/libraries (viewer) → { id, name, kind }[]
 *  GET|POST /api/admin/libraries, PATCH|DELETE /api/admin/libraries/{id}, POST /api/admin/libraries/{id}/scan → 202 */
export interface Library { id: string, name: string, kind: 'movies' | 'series' | 'anime', path: string, enabled: boolean, titleCount: number, fileCount: number, lastScanAt?: string | null, scanning: boolean }
/** GET /api/admin/fs?path= — папки для выбора; пустой path — корни медиа */
export interface FsListing { path: string, parent?: string | null, dirs: { name: string, path: string }[] }

/** GET /api/admin/files?state=uncertain|unmatched|matched&q=&cursor= → Page<AdminFile>
 *  POST /api/admin/files/{id}/match { titleId, season?, episode? } | { create: MetadataHit, season?, episode? } → 204
 *  POST /api/admin/files/{id}/ignore → 204 */
export interface AdminFile {
  id: string, path: string, kind: 'video' | 'audio' | 'subtitle', sizeBytes: number, durationMs?: number | null
  state: 'matched' | 'uncertain' | 'unmatched' | 'ignored'
  guess: { title?: string | null, year?: number | null, season?: number | null, episode?: number | null, studio?: string | null }
  titleId?: string | null, titleName?: string | null
}
/** GET /api/admin/metadata/search?q=&kind=&year=&anime= → MetadataHit[]
 *  POST /api/admin/titles/{id}/identify MetadataHit → 202; POST /api/admin/titles/{id}/refresh → 202
 *  PATCH /api/admin/titles/{id} { title?, originalTitle?, overview?, year?, genres?, ageRating?, anime? } → TitleDetail
 *  DELETE /api/admin/titles/{id} → 204 — убрать из каталога (файлы остаются) */
export interface MetadataHit { provider: 'tmdb' | 'anilist' | 'tvmaze', id: number, kind: Kind, title: string, originalTitle?: string | null, year?: number | null, overview?: string | null, posterUrl?: string | null }

/** GET /api/admin/studios; PATCH /{id} { name?, aliases? }; POST /{id}/merge { into } */
export interface Studio { id: string, name: string, aliases: string[], trackCount: number }
/** GET /api/studios (viewer) → { id, name }[] — для настроек озвучки */

/** GET /api/admin/users; PUT /api/admin/users/{id}/roles { roles } → AdminUser; DELETE /api/admin/users/{id}
 *  PATCH /api/admin/users/{id} { libraryIds?, maxAge? } — что человеку видно; на админа не действует */
export interface AdminUser { id: string, name: string, email?: string | null, avatarUrl?: string | null, roles: Role[], idpAdmin: boolean, lastSeenAt?: string | null, createdAt: string, /** null — все медиатеки */ libraryIds?: string[] | null, /** Старше — не видно нигде; null — без ограничений */ maxAge?: number | null }

/** GET /api/admin/jobs → { running: Job[], queued: number, failed: Job[] }; POST /api/admin/jobs/{id}/retry */
export interface Job { id: string, kind: string, label: string, state: 'queued' | 'running' | 'failed', progress?: number | null, error?: string | null, startedAt?: string | null, /** Стоит: кто-то смотрит, и процессор нужнее ему */ waiting?: boolean }

/** Готовый 4K: сервер заранее улучшает аниме и мультфильмы, и новая версия (Version с подписью «2160p · улучшено») ложится рядом
 *  с исходной. Клиентам он не требует ничего: это обычная версия, но сама она включается только там, где устройство назвало
 *  maxHeight не меньше её высоты; остальные выбирают её вручную. Видео — тайтл целиком, сезон или серия (UpscaleScope).
 *  GET /api/admin/upscale?titleId=&season=&episodeId= → UpscaleState
 *  GET /api/admin/upscale/estimate?…&net= → UpscaleEstimate; если сервер ещё не знает своей скорости — до полуминуты
 *  POST /api/admin/upscale UpscaleScope & { net } → UpscaleState; 409 upscale_unfit — нельзя, no_space — нет места
 *  DELETE /api/admin/upscale?… → UpscaleState — отменить; DELETE /api/admin/upscale/ready?… → UpscaleState — удалить готовое с диска
 *  GET /api/admin/upscale/titles → UpscaleTitle[]
 *  DELETE /api/admin/jobs/{id} → 204 — снять одну такую работу (Job.kind = 'upscale'), идущую или неудачную */
export interface UpscaleScope { titleId: string, season?: number | null, episodeId?: string | null }
export type UpscaleNet = 'fine' | 'fine-clean' | 'max' | 'max-clean'
/** Сколько видео можно улучшить, сколько ждёт или готовится, сколько готово. reason — почему нельзя ничего */
export interface UpscaleState { todo: number, queued: number, ready: number, readyBytes: number, reason?: string | null }
/** ms: null — сервер занят, и мерить скорость сейчас не время */
export interface UpscaleEstimate { ms: number | null, sizeBytes: number, freeBytes: number | null, enough: boolean }
export interface UpscaleTitle { titleId: string, title: string, ready: number, readyBytes: number, queued: number }

/** GET /api/admin/system; DELETE /api/admin/cache → 204 — освободить всё, что сейчас не смотрят */
export interface SystemInfo {
  version: string, uptimeMs: number, ffmpeg?: string | null
  hwaccel: { active: string, available: string[] }
  counts: { titles: number, movies: number, series: number, episodes: number, files: number }
  storage: { path: string, totalBytes: number, freeBytes: number }[]
  /** Раздачи, которые только смотрят */
  cache: { usedBytes: number, limitBytes: number } | null
  sessions: { id: string, user: string, title: string, episode?: string | null, mode: string, decision: PlaybackSession['decision'], positionMs: number, durationMs: number, platform: string }[]
}
/** GET | PATCH /api/admin/settings. Ключи наружу не отдаются: вместо значения — заполнен ли он */
export interface ServerSettings {
  serverName: string
  metadataLang: string
  tmdbConfigured: boolean
  /** только в PATCH */ tmdbKey?: string
  /** Ключ KLIPY: без него гифок в стикерах нет */ gifConfigured?: boolean
  /** только в PATCH */ gifKey?: string
  hwaccel: string
  maxTranscodes: number
  markersEnabled: boolean
  storyboardsEnabled: boolean
  /** Нет субтитров на языке зрителя — искать плагинами, пока он смотрит. Нашлись — приходят ответом на /progress: { subtitles } */
  autoSubtitles?: boolean
  downloadLimitBps?: number | null
  uploadLimitBps?: number | null
  /** Место под раздачи, которые только смотрят: 1…10000 */
  cacheLimitGb: number
  /** Заглядывать внутрь найденных раздач */
  lookInside?: boolean
}
/** Источник — адрес поиска и правила разбора ответа.
 *  GET|POST /api/admin/indexers, PATCH|DELETE /{id}, POST /{id}/test → { ok, error? }; POST /api/admin/indexers/test → { id, name, ok, error? }[] — проверить все */
export interface Indexer {
  id: string
  name: string
  /** plugin — источник из включённого плагина: url пустой, правится на странице плагина, удаляется вместе с ним */
  kind: IndexerKind | 'plugin'
  /** Значок плагина */ icon?: string | null
  /** Сайт просит войти заново */ needsLogin?: boolean
  pluginId?: string | null
  /** У не-torznab — адрес поиска с подстановками: {q}, {season}, {episode}, {season:02}, {categories} */
  url: string
  /** null у torznab и plugin */
  config: IndexerConfig | null
  hasKey: boolean
  hasCookie: boolean
  /** Логин и пароль для config.auth сохранены */
  hasLogin?: boolean
  /** только на запись */ apiKey?: string
  /** только на запись; пустая строка — убрать */ cookie?: string
  /** только на запись; пустая строка — убрать */ username?: string
  /** только на запись; пустая строка — убрать */ password?: string
  enabled: boolean
  lastError?: string | null
  lastOkAt?: string | null
  /** 1…50, меньше — важнее */
  priority?: number
  stats?: { searches: number, failures: number, avgMs?: number | null, taken: number } | null
  /** Не отвечал подряд: до этого времени сервер его пропускает */
  pausedUntil?: string | null
  /** С этого времени не находит того, что находил: сайт изменился */
  changedAt?: string | null
}
/** POST /api/admin/indexers/{id}/try { q?, titleId?, season?, episode? } — поиск на глазах. Название есть в каталоге —
 *  находки сверяют с этим тайтлом, как при обычном поиске */
export interface SourceReport {
  ok: boolean, error?: string | null, code?: string | null, tookMs: number
  /** Тайтл каталога с таким названием */ title: { id: string, name: string, year: number | null } | null
  queries: string[]
  steps: SourceVisit[]
  /** Сколько подошло и не подошло; в списках — не больше ста */ good: number, bad: number
  items: TitleRelease[]
  dropped: { title: string, why: string }[]
  changedAt?: string | null
}
export interface SourceVisit { method: string, url: string, status: number | null, error?: string | null, /** ждал очереди к сайту */ waitMs: number, tookMs: number, bytes: number, cached: boolean }
export type IndexerKind = 'torznab' | 'rss' | 'json' | 'html'
/** Обязательны title и одно из link/details; у rss всё необязательно */
export type IndexerFieldName = 'title' | 'link' | 'details' | 'size' | 'seeders' | 'leechers' | 'published'
export interface IndexerField {
  /** Путь в json, CSS-селектор в html, имя тега в rss */
  select?: string
  /** Атрибут вместо текста */
  attr?: string
  /** Взять первую группу */
  regex?: string
  /** Строка с {value} или с именами полей json */
  template?: string
}
export interface IndexerConfig {
  /** Где лежит список: путь через точки у json, CSS-селектор строки у html; у rss не нужен */
  rows?: string
  fields: Partial<Record<IndexerFieldName, IndexerField>>
  /** Страница раздачи: откуда взять ссылку, если в списке её нет */
  details?: { link: IndexerField }
  headers?: Record<string, string>
  /** Значения для {categories} по виду тайтла */
  categories?: { movie?: string, series?: string, anime?: string }
  /** По умолчанию get */
  method?: 'get' | 'post'
  /** Только у post, подстановки как в адресе */
  body?: string
  /** Кодировка запроса, если не UTF-8: windows-1251 */
  charset?: string
  /** При max > 1 в адресе или теле нужна {page} */
  pages?: { max: number, start: number, step: number }
  /** Пауза между запросами: 0…10000, по умолчанию 1000 */
  delayMs?: number
  /** Селектор, который есть только на странице входа (html) */
  login?: string
  /** Строка проходит, если выполнены все условия */
  filter?: IndexerFilter[]
  /** Вход по форме (html, json). В fields — {username} и {password}; скрытые поля сервер берёт со страницы сам.
   *  check — селектор, который есть только у вошедшего */
  auth?: { url: string, fields: Record<string, string>, check?: string }
}
export interface IndexerFilter { select?: string, attr?: string, regex?: string, /** наоборот: такого быть не должно */ not?: boolean }
/** GET /api/admin/indexers/presets — готовые источники */
export interface IndexerPreset { key: string, name: string, description: string, kind: IndexerKind, url: string, config: IndexerConfig | null }
/** POST /api/admin/indexers/preview { id?, kind, url, config, cookie?, apiKey?, username?, password?, q } — проверка правил до сохранения; id — взять сохранённые секреты */
export interface IndexerPreview {
  ok: boolean
  error?: string | null
  status?: number | null
  /** Начало ответа источника */
  sample?: string | null
  rows: number
  items: { title: string, link: string | null, details: string | null, sizeBytes: number, seeders: number | null, leechers: number | null, publishedAt: string | null }[]
}

/** Плагин — файл .wasm в песочнице сервера.
 *  indexer — источник раздач, subtitles — поиск субтитров, shelves — полки на главной, events — события, как у вебхуков */
export type PluginAbility = 'indexer' | 'subtitles' | 'shelves' | 'events' | 'metadata' | 'actions' | 'schedule' | 'markers' | 'pages' | 'watching' | 'section'
export type PluginValue = string | number | boolean | string[]
export interface PluginSetting {
  key: string
  label: string
  /** list — несколько строк, text-long — большой текст */
  kind: 'text' | 'secret' | 'number' | 'switch' | 'choice' | 'list' | 'text-long'
  note?: string | null
  options?: { value: string, label: string }[] | null
  default?: PluginValue | null
  required?: boolean
}
export interface PluginAbout {
  key: string
  name: string
  version: string
  description: string
  author: string
  homepage?: string | null
  provides: PluginAbility[]
  /** Куда ему можно: example.org, *.example.org */
  hosts: string[]
  settings: PluginSetting[]
  sha256: string
}
/** GET /api/admin/plugins → Plugin[]; PATCH /{id} { enabled?, home?, values? } → Plugin; DELETE /{id}
 *  В values — только изменённые ключи, пустая строка убирает значение. Новый плагин ставится выключенным */
export interface Plugin extends PluginAbout {
  id: string
  /** Без секретов: какие из них сохранены, говорит hasSecrets */
  values: Record<string, PluginValue>
  hasSecrets: string[]
  enabled: boolean
  /** Пускать в домашнюю сеть */
  home: boolean
  /** Версия в каталоге новее установленной */
  update?: string | null
  lastError?: string | null
  lastOkAt?: string | null
}
/** POST /api/admin/plugins/inspect { url, sha256? } или сам файл (application/wasm, до 20 МБ) → PluginOffer.
 *  POST /api/admin/plugins { token } → Plugin: установить или обновить, настройки остаются */
export interface PluginOffer extends PluginAbout {
  token: string
  /** Установленная версия, если это обновление */
  replaces?: string | null
  /** Адреса, которых у установленной версии не было */
  newHosts: string[]
}
/** POST /api/admin/plugins/{id}/test { q? } */
export interface PluginTest { ok: boolean, error?: string | null, items?: { title: string, note?: string | null }[] | null }
/** GET /api/admin/plugins/{id}/log — последние 200 */
export interface PluginLogLine { at: string, level: string, text: string }
/** GET|POST /api/admin/plugins/catalogs { url }, DELETE /{id} */
export interface PluginCatalog { id: string, url: string, name: string, error?: string | null, /** каталог самого DalyCinema: есть всегда, отключить нельзя */ official?: boolean }
/** GET /api/admin/plugins/available — последние версии из всех каталогов */
export interface PluginAvailable { key: string, name: string, description: string, author: string, version: string, url: string, sha256: string, /** название каталога */ catalog: string, /** установленная версия */ installed?: string | null }

/** GET /api/versions/{id}/subtitles/find?lang= → FoundSubtitle[]
 *  POST /api/versions/{id}/subtitles/take { pluginId, id } → SubtitleTrack с uploaded: true */
export interface FoundSubtitle { icon?: string | null, pluginId: string, /** название плагина */ plugin: string, id: string, name: string, lang: string, note?: string | null, /** сделаны для этого файла */ sure?: boolean }

// ─── Управление: люди ───

/** null — без предела. На администраторов пределы не действуют */
export interface Limits {
  /** Сколько можно смотреть сразу */
  streams: number | null
  /** Потолок качества: 720 | 1080 | 2160 */
  height: number | null
  transcode: boolean
  requestsPerWeek: number | null
  autoApprove: boolean
  /** Скачано насовсем за 30 дней */
  downloadsGb: number | null
  /** Может сохранить файл к себе на устройство */
  download: boolean
  /** Копии в приложении для просмотра без сети. null — не решали: открыто тем, кто смотрит без ограничений */
  offline?: boolean | null
}
export type PersonStatus = 'active' | 'waiting' | 'blocked' | 'expired'
/** GET /api/admin/users?q=&status=&role=&sort=name|seen|watched → People
 *  PATCH /api/admin/users/{id} PersonPatch; POST /api/admin/users/bulk { ids, patch } → { done, skipped: { id, reason }[] } */
export interface PersonRow extends AdminUser {
  status: PersonStatus
  /** До какого дня открыт доступ */
  accessUntil: string | null
  limits: Limits
  /** Заметка для администраторов: человек её не видит */
  note: string | null
  invitedBy: string | null
  devices: number
  nowPlaying: string | null
  watchedMs30: number
}
export interface People { items: PersonRow[], counts: Record<PersonStatus, number> }
export interface PersonPatch { roles?: Role[], libraryIds?: string[] | null, maxAge?: number | null, blocked?: boolean, accessUntil?: string | null, limits?: Partial<Limits>, note?: string | null, presetId?: string }
/** GET /api/admin/users/{id} */
export interface PersonDetails extends PersonRow {
  sessions: DeviceSession[]
  playing: NowPlaying[]
  stats: { totalMs: number, titles: number, /** последние 30 */ days: { date: string, ms: number }[], topGenres: { name: string, share: number }[] }
  requests: { pending: number, approved: number, declined: number }
  downloads: { count: number, bytes: number }
  /** null — администраторы историю не видят (настройка adminsSeeHistory) */
  history: HistoryRow[] | null
}
/** DELETE /api/admin/users/{id}/sessions/{sid}, DELETE …/sessions — все */
export interface DeviceSession { id: string, name: string, platform: string, createdAt: string, lastSeenAt: string, current: boolean }
export interface HistoryRow { titleId: string, title: string, episode: string | null, platform: string, startedAt: string, watchedMs: number, completed: boolean }

/** GET|POST /api/admin/presets, PATCH|DELETE /{id}. Набор — заготовка: дальше человек живёт сам */
export interface Preset { id: string, name: string, roles: Role[], libraryIds: string[] | null, maxAge: number | null, limits: Limits, builtin: boolean }
/** GET|POST /api/admin/invites, DELETE /{id} — отозвать */
export interface Invite {
  id: string, name: string | null, roles: Role[], libraryIds: string[] | null, maxAge: number | null, limits: Limits
  accessDays: number | null, uses: number | null, used: number, expiresAt: string | null, createdAt: string, createdBy: string | null
  people: { id: string, name: string }[]
  /** Только в ответе на создание: код хранится хешем */
  url?: string
}
export interface InviteBody { name?: string, presetId?: string, roles: Role[], libraryIds: string[] | null, maxAge: number | null, limits?: Limits, accessDays: number | null, uses: number | null, expiresInDays: number | null }
/** GET /api/invites/{code} — без входа; принять: переход на GET /api/auth/oidc/login?invite=<код> */
export interface InviteView { serverName: string, invitedBy: string | null, expiresAt: string | null }

// ─── Управление: обзор и сервер ───

/** DELETE /api/admin/playing/{id} { message? } — остановить; POST /api/admin/playing/{id}/message { text } */
export interface NowPlaying {
  id: string, user: { id: string, name: string, avatarUrl: string | null }, titleId: string, title: string, episode: string | null, posterUrl: ImageUrl | null
  platform: string, device: string | null, positionMs: number, durationMs: number, paused: boolean
  video: 'direct' | 'copy' | 'transcode', audio: 'direct' | 'copy' | 'transcode', /** почему перекодируется */ why: string | null, height: number | null, bitrate: number | null
}
export interface Attention { key: string, level: 'info' | 'warn' | 'error', kind: 'people' | 'requests' | 'jobs' | 'sources' | 'changed' | 'plugins' | 'agent' | 'files' | 'space' | 'follow' | 'backup' | 'tmdb' | 'model' | 'reports' | 'problems', count: number, text: string, link: string, /** дело плагина: его значок */ icon?: string | null }
export interface SetupStep { key: 'library' | 'tmdb' | 'source' | 'people' | 'model', done: boolean, optional: boolean }
/** GET /api/admin/overview */
export interface Overview {
  attention: Attention[]
  playing: NowPlaying[]
  /** Последние 14 дней */
  activity: { date: string, ms: number, people: number }[]
  storage: { path: string, freeBytes: number, totalBytes: number }[]
  counts: { movies: number, series: number, episodes: number, people: number, waiting: number }
  recent: { titleId: string, title: string, posterUrl: ImageUrl | null, addedAt: string }[]
  /** null — всё настроено или спрятано */
  setup: SetupStep[] | null
}
/** GET /api/admin/schedule; POST /api/admin/schedule/{key}/run → 202 */
export interface ScheduleRow { key: string, name: string, note: string | null, everyMs: number, lastAt: string | null, lastMs: number | null, lastError: string | null, nextAt: string | null, running: boolean, /** задача плагина: его значок */ icon?: string | null, pluginId?: string | null }
// ─── Журнал передачи ───

/** Плеер шлёт в POST /playback/{id}/progress полем health: что было с прошлого отчёта. about — один раз за сеанс: что за устройство.
 *  Ответ: 204 или { message?, trouble? }; trouble — беда, повторившаяся три отрезка подряд, приходит один раз */
export interface FlowHealth {
  ms: number, /** сколько из них видео шло */ playedMs: number
  /** Раскодировано, выброшено, выведено на экран; null — браузер не считает */
  frames?: number | null, dropped?: number | null, shown?: number | null
  /** Сколько раз в секунду обновлялся экран; самая долгая остановка страницы */
  screenHz?: number | null, freezeMs?: number | null
  aheadMs?: number | null, stalls: number, stallMs: number, seeks: number, netBps?: number | null, rate?: number | null
  /** Расхождение с комнатой */
  driftMs?: number | null, hidden: boolean, error?: string | null
}
/** Кто мешал: перемотки вслед за комнатой, раздача, сервер, сеть, раскодирование, вывод на экран, зависшая страница */
export type FlowTrouble = 'jumps' | 'source' | 'server' | 'net' | 'decode' | 'screen' | 'page'
/** GET /api/admin/flow?user=&bad=true&before= → Feed<Flow>; before — из next. Хранится 14 дней.
 *  title и episode пусты, если администраторам историю видеть не положено */
export interface Flow {
  id: string, userId: string, userName: string, title: string | null, episode: string | null, platform: string, device: string | null
  way: { video: 'direct' | 'copy' | 'transcode', audio: 'direct' | 'copy' | 'transcode', why: string | null, width: number, height: number, toHeight: number | null, fps: number | null, bitrate: number | null, hdr: string | null, torrent: boolean }
  about: { ua?: string, engine?: string, screen?: string, cores?: number, memoryGb?: number, net?: string, gpu?: string, /** раскодирует видеокарта */ hardware?: boolean, smooth?: boolean } | null
  /** Сколько отрезков прошло гладко и сколько — с бедой каждого вида */
  smooth: number, trouble: Partial<Record<FlowTrouble, number>>, startedAt: string, lastAt: string
}
/** Отрезок с health или событие с note */
export interface FlowLine {
  at: string, positionMs: number
  health?: FlowHealth, served?: { parts: number, bytes: number, waitMs: number, failed: number }, torrent?: { downBps: number, peers: number } | null, trouble?: FlowTrouble | null
  note?: 'slowPart' | 'failedPart' | 'closed', part?: string, ms?: number, text?: string
}
/** GET /api/admin/flow/{id}: строки от свежих к старым, не больше 1500 */
export interface FlowDetails { flow: Flow, lines: FlowLine[] }

/** GET /api/admin/logs?level=&q=&before=&after= */
export interface LogLine { at: string, level: 'error' | 'warn' | 'info' | 'debug' | 'trace', target: string, text: string }
/** GET /api/admin/audit?user=&kind=&before= — kind целиком или только раздел; before — номер из next */
export interface AuditRow { id: string, at: string, by: { id: string | null, name: string } | null, /** раздел и действие через точку: person.edit */ kind: string, target: string | null, text: string, changes: { field: string, from: unknown, to: unknown }[] }
export interface Feed<T> { items: T[], next: string | null }
/** GET /api/admin/search?q= */
export interface AdminHit { kind: 'title' | 'person' | 'source' | 'plugin' | 'library', id: string, name: string, note: string | null, link: string, icon?: string | null }
/** GET|POST /api/admin/keys, DELETE /{id} */
export interface ApiKey { id: string, name: string, scopes: ApiScope[], createdAt: string, lastUsedAt: string | null, /** только в ответе на создание */ key?: string }
export type ApiScope = 'read' | 'library' | 'admin'
/** GET /api/admin/backup — последняя копия; POST → 202 — сделать сейчас; GET /api/admin/backup/file — скачать */
export interface BackupState { at: string | null, sizeBytes: number | null, state: 'none' | 'running' | 'ok' | 'error', error: string | null }
/** GET /api/admin/settings/export; POST /api/admin/settings/import?dry=true — что изменится */
export interface ImportPlan { changes: { kind: string, name: string, action: 'add' | 'change' | 'skip', text: string | null }[] }
/** GET /api/admin/providers — кто умеет описывать: tmdb, anilist, tvmaze, plugin:<key> */
export interface Provider { id: string, name: string, kinds: ('info' | 'images')[], pluginId?: string | null, ready: boolean, note?: string | null, icon?: string | null }

/** Дополнение к GET|PATCH /api/admin/settings; вложенное правится частично. Старый сервер этого не отдаёт */
export interface ServerSettings {
  adminsSeeHistory?: boolean
  /** только в PATCH */ setupHidden?: boolean
  playback?: {
    /** Когда предлагать «Продолжить»: доля просмотренного, % */
    resumeMinPct: number, resumeMaxPct: number, resumeMinMs: number
    /** Потолок битрейта, бит/с; null — без предела */
    maxBitrate: number | null, throttle: boolean, preset: string, crf: number, threads: number
    toneMapping: 'auto' | 'off', toneMappingAlgorithm: string, hevcOutput: boolean, stereoBoost: number
  }
  branding?: { loginText: string | null, css: string | null, accentLogo: boolean }
  trickplay?: { intervalMs: number, width: number }
}
export interface LibraryOptions {
  metadataLang: string | null, imageLang: string | null, country: string | null
  /** По порядку: первый заполняет, следующие дополняют пустое */
  providers: string[], imageProviders: string[]
  readNfo: boolean, writeNfo: boolean, watch: boolean, refreshDays: number | null, subtitleLangs: string[], chapterImages: boolean, hideFromHome: boolean
}
export interface Library { paths?: string[], options?: LibraryOptions }

// ─── Плагины: договор 2 ───

export interface PluginSetting { min?: number | null, max?: number | null, step?: number | null, /** choice: можно несколько */ many?: boolean, /** заголовок группы */ group?: string | null, /** показывать, когда другая настройка равна этому */ when?: { key: string, is: PluginValue } | null }
/** titles — читать каталог, без людей и просмотров */
export type PluginAccess = 'titles'
/** POST /api/admin/plugins/{id}/rollback { version }; PATCH + { autoUpdate }; GET /{id}/log?after= */
export interface Plugin {
  /** адрес `/api/plugins/art/…`; SVG приложения просят картинкой: `?png=<сторона>` */ icon?: string | null, changelog?: string | null, readme?: string | null
  stats?: { calls: number, failures: number, avgMs: number | null, lastMs: number | null } | null
  /** Три прошлые версии: к ним можно вернуться */
  versions?: { version: string, installedAt: string }[]
  autoUpdate?: boolean, hasPage?: boolean, categories?: string[], access?: PluginAccess[]
  /** Сайт просит войти заново */ needsLogin?: boolean
  /** Сбоил подряд и отдыхает до этого времени */
  restingUntil?: string | null
}
export interface PluginOffer { icon?: string | null, changelog?: string | null, readme?: string | null, access?: PluginAccess[], newAccess?: PluginAccess[] }
/** catalog: 'builtin' — приехал вместе с сервером */
export interface PluginAvailable { icon?: string | null, readme?: string | null, provides?: PluginAbility[], hosts?: string[], categories?: string[] }

/** Как плагин выглядит в каталоге. Снимки — адреса нашего сервера: чужие он забирает сам */
export interface PluginLook { screenshots?: string[] | null, links?: { site?: string | null, source?: string | null, support?: string | null } | null, sizeBytes?: number | null, updatedAt?: string | null, license?: string | null }
export interface PluginAbout extends PluginLook { categories?: string[] }
export interface PluginAvailable extends PluginLook { changelog?: string | null, access?: PluginAccess[] }

/** GET /api/plugins/pages — страницы, которые можно открыть; everyone — не только администраторам */
export interface PluginDoor { pluginId: string, plugin: string, title: string, icon?: string | null, audience: 'admin' | 'everyone' }
/** GET /api/plugins/{id}/page?path=&q=&page=, POST /api/plugins/{id}/page { path, form } → PluginPage. Ни HTML, ни скриптов в ответе нет */
export interface PluginPage { title: string, blocks: PluginBlock[], /** после отправки формы */ message?: string | null, /** перечитывать страницу раз в столько */ refreshMs?: number | null }
export type PluginBlock =
  | { kind: 'heading', text: string }
  | { kind: 'text', text: string }
  | { kind: 'divider' }
  | { kind: 'stats', items: { label: string, value: string, note?: string | null }[] }
  | { kind: 'table', columns: string[], rows: string[][] }
  | { kind: 'list', items: { title: string, note?: string | null, /** путь страницы плагина */ path?: string | null, /** или ссылка наружу, https */ link?: string | null, /** отправляют пустую форму на path */ buttons?: { label: string, path: string, icon?: string | null, confirm?: string | null }[] }[] }
  | { kind: 'cards', title?: string | null, items: TitleCard[] }
  | { kind: 'form', path: string, fields: PluginSetting[], submit: string }
  | { kind: 'button', label: string, path: string, confirm?: string | null }
  | { kind: 'chart', title: string, unit?: string | null, points: { label: string, value: number }[] }
  // Договор 3
  | { kind: 'image', /** адрес нашего сервера */ url: string, note?: string | null }
  | { kind: 'progress', label: string, value: number, max: number, note?: string | null }
  | { kind: 'tabs', items: { title: string, path: string }[], current: string }
  | { kind: 'search', path: string, value: string, label?: string | null }
  | { kind: 'pager', path: string, page: number, pages: number, q: string }
/** GET /api/plugins/actions?title=&episode= → PluginAction[]; POST /api/plugins/{pluginId}/actions/{key} { titleId, episodeId? } → { message?, link?, refresh? } */
export interface PluginAction { pluginId: string, plugin: string, /** значок самого плагина */ pluginIcon?: string | null, key: string, label: string, /** имя значка действия: refresh, link, download, star, bell, trash */ icon?: string | null, confirm?: string | null }

// ─── Плагины: договор 3, аккаунты ───

export interface PluginSetting { /** каждый вводит своё у себя в настройках */ personal?: boolean }
export interface PluginLogin {
  kind: 'none' | 'password' | 'cookie' | 'token' | 'oauth'
  label?: string | null
  note?: string | null
  /** Каким адресам предназначен; пусто — главному */
  hosts?: string[]
}
/** own — только свой, shared — только общий, any — и так и так. Способ выбирает человек */
export interface PluginSignIn { for: 'own' | 'shared' | 'any', ways: PluginLogin[] }
/** Чем вошли. Ни пароля, ни ключа, ни cookie сервер назад не отдаёт */
export interface PluginAccount {
  way: PluginLogin['kind'] | null
  login?: string | null
  userAgent?: string | null
  state: 'none' | 'connected' | 'login'
  error?: string | null
  /** Вход кончится сам */
  endsAt?: string | null
  lastOkAt?: string | null
}
/** GET /api/me/plugins → MyPlugin[]; PATCH /{id} { values?, watching?, ownAgent?, enabled?, viaAgent? } → MyPlugin
 *  (enabled и viaAgent — только у своего плагина); POST /{id}/test → { ok, error?, code? }.
 *  PUT /{id}/account { way, login?, password?, code?, token?, cookies?, site?, endsAt?, userAgent? } → MyPlugin; DELETE — отключить.
 *  Коды ошибок: plugin_code — сайт ждёт одноразовый код, повторить с code; plugin_cookie_refused; plugin_account — нужен свой аккаунт;
 *  plugin_login — войти заново. То же для общего аккаунта — /api/admin/plugins/{id}/account, в ответ Plugin */
export interface MyPlugin {
  /** Личный: человек сам поставил его из каталога, и работает он только у него */
  own: boolean
  enabled: boolean
  version: string
  /** Личный плагин ходит на сайт через общего домашнего агента; commonAgent — такой есть и он на связи */
  viaAgent: boolean
  commonAgent: boolean
  /** Версия новее из каталога — у личного */
  update?: string | null
  id: string, key: string, name: string, icon?: string | null, description: string, site?: string | null, hosts: string[], provides: PluginAbility[]
  /** Только личные */
  settings: PluginSetting[], values: Record<string, PluginValue>, hasSecrets: string[]
  signIn?: PluginSignIn | null
  /** Администратор ещё не ввёл приложение для входа через сайт */
  noOauth?: boolean
  account: PluginAccount
  /** Без своего аккаунта сработает общий */
  shared: boolean
  /** Рассказывать ли плагину о просмотре; null — он не просит */
  watching: boolean | null
  needsAccount: boolean
  ownAgent: boolean
  /** На связи агент самого человека */
  hasAgent: boolean
}
/** GET /api/me/plugins/catalog → MyCatalog: то, что пригодится одному человеку. Поставить — в два шага:
 *  POST /api/me/plugins/inspect { key } → PluginOffer (права и адреса), затем POST /api/me/plugins { token } → MyPlugin; так же обновляется.
 *  DELETE /api/me/plugins/{id} — удалить свой */
export interface MyCatalog { /** Администратор мог закрыть; гостям и детям закрыто сразу */ allowed: boolean, plugins: (PluginAvailable & { /** Такой же уже стоит для всех: свой займёт его место */ common: boolean })[] }
/** GET /api/admin/users/{id}/plugins. Ни имени на сайте, ни введённого здесь нет. PATCH …/{plugin} { enabled } — личный плагин;
 *  DELETE …/{plugin} — удалить личный или отключить аккаунт в общем; DELETE /api/admin/users/{id}/agents/{agent} — отключить компьютер */
export interface PersonPlugins {
  plugins: { id: string, key: string, name: string, icon?: string | null, version: string, provides: PluginAbility[], hosts: string[], own: boolean, enabled: boolean, personal: boolean, watching: boolean, ownAgent: boolean, state: PluginAccount['state'], lastError?: string | null, lastOkAt?: string | null, calls?: number | null, failures?: number | null }[]
  computers: OwnComputer[]
}
/** POST …/oauth { device?, app? }; дальше POST …/oauth/finish { state } → { done }. Сайт возвращает человека на
 *  /settings/plugins?oauth=<state>, в приложении — dalycinema://plugins?oauth=<state>. С userCode — вход по коду с экрана */
export interface PluginOAuthStart { state: string, url: string, userCode?: string | null, urlComplete?: string | null, intervalMs?: number | null, expiresAt?: string | null }
export interface PluginAbout { signIn?: PluginSignIn | null }
/** PATCH + { sharedAccount?, oauthApp?: { id, secret } } */
export interface Plugin {
  /** Есть что заполнить самому человеку */
  personal?: boolean
  /** Кто не подключил свой аккаунт, пользуется общим */
  sharedAccount?: boolean
  /** Общий; null — плагин входить не умеет */
  account?: PluginAccount | null
  /** own — номер приложения дал сам плагин */
  oauth?: { redirect: string, own: boolean, clientId: string | null } | null
  people?: { userId: string, name: string, state: PluginAccount['state'], watching: boolean }[]
  abilities?: { ability: PluginAbility, calls: number, failures: number, lastAt: string, lastMs: number, error?: string | null }[]
}
/** POST /api/admin/plugins/{id}/try { ability, q?, titleId?, path? } — что ушло плагину и что пришло. dry — ничего не отправляли */
export interface PluginTrial { ok: boolean, error?: string | null, code?: string | null, tookMs: number, sent?: string | null, got?: string | null, count?: number | null, dry?: boolean }
/** GET /api/plugins/sections?title= — блоки на странице тайтла, без форм и кнопок */
export interface PluginSection { pluginId: string, plugin: string, icon?: string | null, title: string, blocks: PluginBlock[] }

// ─── Домашний агент ───

/** GET /api/admin/agent. Программа на домашнем компьютере: через неё сервер ходит на сайты тех источников и плагинов,
 *  у которых включено viaAgent. Не на связи — host, version и os последние известные */
export interface HomeAgentState {
  /** null — агент не настроен */
  token: { id: string, createdAt: string, lastSeenAt: string | null } | null
  online: boolean
  host: string | null
  version: string | null
  os: string | null
  /** Что разрешено в самом агенте */
  homeNetwork: boolean
  thisComputer: boolean
  /** На связи с этого времени */
  since: string | null
  /** Дорога до агента и обратно */
  tookMs: number | null
}
/** POST /api/admin/agent/token — токен виден один раз, прежний сразу перестаёт действовать; DELETE — отозвать */
export interface HomeAgentToken { id: string, token: string }
/** GET /api/me/agents. Свои компьютеры человека: через них плагины ходят от его имени, и только от его.
 *  POST /api/me/agents { name } → HomeAgentToken — для приложения, где человек уже вошёл; код agents_limit — места нет.
 *  POST /api/me/agents/code → { code, expiresAt }: программа меняет код на токен сама. PATCH /{id} { name?, main? }; DELETE /{id} — отключить.
 *  Дорога запроса: его компьютер → общий, если он включён у источника или плагина → сам сервер. С Settings.onlyOwnAgent запасного пути
 *  нет: код ошибки own_agent_offline */
export interface OwnAgents {
  /** Нельзя — новых не подключить */
  allowed: boolean
  max: number
  computers: OwnComputer[]
  /** Общий компьютер сервера: чей он и как называется, не сообщаем. null — его нет */
  shared: { online: boolean, lastSeenAt: string | null } | null
  /** Готовые программы, которые раздаёт сам сервер: GET /api/agent/files/{file} */
  programs: AgentProgram[]
}
export interface OwnComputer {
  id: string, name: string, version: string | null, os: string | null
  /** Выбран основным: пока он на связи, запросы идут через него. Иначе — тот, что подключён раньше остальных */
  main: boolean
  online: boolean
  createdAt: string, lastSeenAt: string | null
  since: string | null, tookMs: number | null
}
export interface AgentProgram { os: 'windows' | 'linux' | 'macos', arch: 'x86_64' | 'aarch64', file: string, sizeBytes: number }
/** Можно ли человеку подключать свой компьютер */
export interface Me { ownAgent?: boolean, /** Может ставить себе плагины, и есть хотя бы один каталог */ ownPlugins?: boolean }
/** Только через свой компьютер: не на связи — лучше никак, чем другим адресом */
export interface Settings { onlyOwnAgent?: boolean }
/** null — не решено: можно тем, кто сам выбирает раздачи */
export interface Limits { ownAgent?: boolean | null, /** null — решает сервер: можно всем, кроме гостей и детей */ ownPlugins?: boolean | null }
/** У источника из плагина это флаг самого плагина. В PATCH — тоже. Агента нет — код ошибки agent_offline */
export interface Indexer { viaAgent?: boolean }
export interface Plugin { viaAgent?: boolean }

// ─── Рекомендации ───
// Советуем из всего кино, а не только из своих файлов. Без модели смысла и сети вкуса всё работает на правилах.

/** Полки GET /api/explore: for-you, mood (похоже по настроению на …), gems, unusual (вне привычного), evening (до 100 минут),
 *  again (давно не виделись). У карточки: reason — правда о том, почему она здесь; match — 0…100, только когда уверены */
export interface DiscoverItem { match?: number | null }

/** Тайтл, о котором говорят: свой — titleId, любой другой — external */
export interface TasteTarget { titleId?: string, external?: { source: string, id: number, kind: 'movie' | 'series' } }
/** PUT /api/feedback → 204; действует сразу. null — забыть ответ */
export interface Feedback extends TasteTarget { value: 'more' | 'less' | 'hide' | null }
/** POST /api/impressions Impression[] → 204: что показано на экране и что открыли. До 100 за раз */
export interface Impression extends TasteTarget { shelf: string, place: number, event: 'shown' | 'opened' }

/** GET /api/search/meaning?q= — поиск по описанию. ready=false: модель не включена */
export interface MeaningSearch { ready: boolean, items: DiscoverItem[] }

/** GET /api/onboarding; POST { liked: TasteTarget[], disliked: TasteTarget[] } → 204, пустые списки — пропустил */
export interface Onboarding { needed: boolean, items: DiscoverItem[] }

/** GET /api/taste; PATCH /api/taste/facets/{key} { muted } → TasteProfile; DELETE /api/taste → 204: начать заново, история остаётся */
export interface TasteProfile {
  facets: { key: string, kind: 'genre' | 'theme' | 'mood' | 'country' | 'studio', name: string, /** 0…1 */ share: number, examples: DiscoverItem[], muted: boolean }[]
  people: { name: string, role: string, count: number }[]
  decades: { decade: number, share: number }[]
  /** Готовые фразы на языке человека */
  notes: string[]
  /** По скольким просмотрам и оценкам это посчитано */
  signals: number
  network: 'off' | 'learning' | 'on'
}

/** POST /api/pick → { items: DiscoverItem[] }, до трёх. withUsers — id из GET /api/pick/people → { id, name }[]:
 *  только те, кто разрешил (Settings.companions). Чужой вкус в reason не раскрывается */
export interface PickRequest {
  minutes?: number, mood?: 'light' | 'tense' | 'sad' | 'smart' | 'cozy' | 'any', kind?: 'movie' | 'series' | 'anime'
  withUsers?: string[], text?: string
  /** Уже предложенное: «Ещё варианты» */
  skip?: TasteTarget[]
  /** Только то, что можно включить сейчас */
  available?: boolean
}
/** Разрешить другим подбирать кино вместе со мной; по умолчанию нет */
export interface Settings { companions?: boolean }

/** GET /api/admin/taste */
export interface AdminTaste {
  meaning: {
    state: 'off' | 'downloading' | 'indexing' | 'ready' | 'error'
    /** 0…1 — загрузка или подсчёт */
    progress: number | null
    /** Сколько скачать, а у включённой — сколько занимает */
    sizeBytes: number
    model: string, license: string, source: string
    titles: number, total: number
    error: string | null
  }
  network: {
    /** off — не хватает данных, learning — учится сейчас, rules — обучена, но правила точнее, on — работает */
    state: 'off' | 'learning' | 'rules' | 'on'
    active: TasteNetwork | null
    versions: TasteNetwork[]
    rows: number, needed: number
    note: string | null
  }
  /** По неделям, последние 8, старые сверху */
  quality: { week: string, shown: number, opened: number, watched: number, hidden: number }[]
}
export interface TasteNetwork {
  version: number, trainedAt: string, active: boolean, rows: number
  /** Точность на отложенной части, AUC 0…1 */
  network: number, rules: number
  /** Уверенность, что сеть лучше правил, 0…1 */
  confidence: number
  /** Сеть общая, а у каждого человека ещё и своя поправка к ней: включается, если с ней точнее */
  personal?: boolean
  note: string | null
}
/** POST /api/admin/taste/model → 202 — скачать и включить; DELETE → 204 — выключить и удалить файлы;
 *  POST /api/admin/taste/train → 202 — обучить сейчас */

// ─── Аниме: свои статусы и оценки, расписание, сезоны, филлеры, перенос списка ───
//
// Одно правило статусов: поставленное рукой держится, пока человек его не сменит; «В планах» — это «Мой список»; остальное ведут
// просмотры: начал — «Смотрю», досмотрел законченное — «Просмотрено». Подробно — docs/decisions.md.
export type WatchStatus = 'watching' | 'planned' | 'completed' | 'paused' | 'dropped'
/** Прежний сервер этого не знает */
export interface TitleCard { myStatus?: WatchStatus | null, /** 1–10 */ myScore?: number | null }
/** Свои отметки: карточка своего тайтла в списках и расписании */
export interface DiscoverItem { inList?: boolean, myScore?: number | null }
/** Оценка и «нравится» — одно мнение: от 8 — нравится, до 4 — нет. Последнее слово снимает противоречащее ему прежнее. */
/** PUT /api/titles/{id}/status { status: WatchStatus | null } и PUT /api/titles/{id}/score { score: 1–10 | null } → Marks */
export interface Marks { myStatus: WatchStatus | null, myScore: number | null, inList: boolean, /** «нравится», каким оно вышло; прежний сервер не присылает */ liked?: -1 | 0 | 1 }
/** GET /api/my?status=&anime=&sort=updated|title|score|rating&page= — вкладки статусов, вместе с тем, чего на сервере нет */
export interface MyPage extends ExplorePage { total: number, counts: Record<WatchStatus, number> }

/** Серия снята не по первоисточнику; пересказ прежних */
export interface Episode { filler?: boolean, recap?: boolean }
/** «Следующая» и автопереход перешагивают филлеры и пересказы */
export interface TitlePrefs { skipFillers?: boolean | null }

/** GET /api/titles/{id}/anime → AnimeInfo | null: спрашивает AniList и Jikan, если ещё не спрашивали, и ждёт до 8 с.
 *  В TitleDetail лежит то, что уже известно; null — не аниме или ещё не спрашивали */
export interface AnimeInfo {
  format: 'TV' | 'TV_SHORT' | 'MOVIE' | 'ONA' | 'OVA' | 'SPECIAL' | 'MUSIC' | null
  /** ORIGINAL, MANGA, LIGHT_NOVEL, WEB_NOVEL, NOVEL, VISUAL_NOVEL, VIDEO_GAME, OTHER… */
  source: string | null
  status: 'RELEASING' | 'FINISHED' | 'HIATUS' | 'NOT_YET_RELEASED' | 'CANCELLED' | null
  /** Продолжение объявлено, но ещё не началось */
  announced: boolean
  studios: string[]
  episodes: number | null
  /** season: null — этой серии в нашем списке ещё нет, номер — как у AniList */
  next: { airsAt: string, season: number | null, episode: number } | null
  characters: { name: string, imageUrl: string | null, main: boolean, actor: { /** есть страница человека */ personId: string | null, name: string, photoUrl: string | null } | null }[]
  /** Сколько серий — филлеры и пересказы */
  fillers: number
  malId: number | null
  anilistId: number
}
export interface TitleDetail { animeInfo?: AnimeInfo | null }

/** GET /api/anime/schedule?from=&to= (RFC 3339, до 8 дней). mine — в списке, смотрю или слежу; here — серия уже на сервере */
export interface Airing { airsAt: string, episode: number, format: AnimeInfo['format'], item: DiscoverItem, mine: boolean, here: boolean }
/** ready: false — AniList о каких-то днях ещё не ответил */
export interface AnimeSchedule { ready: boolean, items: Airing[] }
export type SeasonName = 'winter' | 'spring' | 'summer' | 'fall'
/** GET /api/anime/season?season=&year=&sort=popular|rating|taste&format=tv|movie|ova&page=; без сезона — нынешний.
 *  taste — весь сезон одной страницей по вкусу человека, без начатого, брошенного и скрытого */
export interface SeasonPage extends ExplorePage { season: SeasonName, year: number }
// GET /api/anime/random → DiscoverItem: своё, чего человек не видел, иначе из популярного; 404 — выбрать не из чего

// ─── Своя озвучка: любимые студии (Settings.audioStudios) и та, что выбрана для самого тайтла ───

/** Студия человека у тайтла: here — на сервере, иначе только в известных раздачах (их видит тот, кому можно их искать) */
export interface DubMark { studio: string, here: boolean }
export interface TitleCard { dub?: DubMark | null }
export interface DiscoverItem { dub?: DubMark | null }
/** До какой серии дошла студия; у фильма season и episode — null. release — только если в раздачах озвучено дальше, чем на сервере;
 *  all — озвучено всё, что вышло */
export interface DubReach { studioId: string, studio: string, here: DubPlace | null, release: DubPlace | null, all: boolean }
export interface DubPlace { season: number | null, episode: number | null }
export interface TitleDetail { dubs?: DubReach[] }
/** Студии, которые человек отказался отметить любимыми */
export interface Settings { dubsDeclined?: string[] }
/** GET /api/anime/dubs — любимые студии и та, в чьей озвучке человек и так смотрит */
export interface MyDubs { studios: { id: string, name: string }[], suggest: { id: string, name: string } | null }

/** Перенос списков, всегда только свой. GET /api/lists/import → ListImport | null; POST { name } — список с AniList, POST /file?name= —
 *  файл телом (до 10 МБ, можно в gzip): DalyCinema, MyAnimeList, Shikimori, Letterboxd (и ZIP целиком) или IMDb, формат узнаётся сам → 202;
 *  POST /start → 202 — перенести прочитанное; DELETE → 204 — забыть или остановить. Рукой поставленное и начатое здесь не меняется */
export interface ListImport {
  source: 'anilist' | 'mal' | 'dalycinema' | 'letterboxd' | 'imdb', name: string
  /** reading → ready → running → done; failed — в error причина */
  state: 'reading' | 'ready' | 'running' | 'done' | 'failed'
  done: number, total: number
  /** Сколько из найденного уже стоит здесь: перенос этого не изменит */
  known: number
  /** Названия, которых не нашлось */
  missing: string[]
  /** Сколько чего нашлось, пока state = ready; none — только оценка */
  statuses: Partial<Record<WatchStatus | 'none', number>>
  /** moved — поставлено, kept — осталось своё, added — заведено новых тайтлов, lost — просмотров серий, которых здесь нет */
  result: { moved: number, kept: number, added: number, lost: number } | null
  error: string | null
}
/** GET /api/lists/export → сколько тайтлов в каждом файле; GET /api/lists/export/{json|mal|letterboxd|imdb} — сам файл */
export type ListExport = Record<'json' | 'mal' | 'letterboxd' | 'imdb', number>

// ─── Быстрый просмотр карточки и «без спойлеров» ───

/** GET /api/titles/{id}/glance → то, чего на карточке нет. trailer — только свой файл: его адрес играет без сеанса просмотра */
export interface Glance { card: TitleCard, target: PlayTarget | null, trailer: { url: string, durationMs: number | null } | null }
/** Прятать кадр, название и описание серий, которых человек ещё не начинал; по умолчанию нет */
export interface Settings { noSpoilers?: boolean }

// ─── Фильмы: когда выйдут и саги ───

/** Фильм ещё не вышел в хорошем качестве. showing — уже идёт в кино; cinema и home — дни (2026-12-03), home: null — не объявлен.
 *  PUT|DELETE /api/titles/{id}/wait → 204 — сказать, когда выйдет (уведомление released или available). Ничего не ищет и не качает */
export interface Premiere { showing: boolean, cinema: string, home: string | null, waiting: boolean }
export interface DiscoverItem { premiere?: Premiere | null }
export interface TitleDetail { premiere?: Premiere | null, /** фильм или сериал — часть саги */ saga?: { id: string, name: string } | null }
/** Полка с переключателем: остальные полки берут по /explore/{id}. Первая из них — эта же */
export interface ExploreShelf { choices?: { id: string, title: string }[] | null }
/** out — уже вышла, date — когда; progress — 0…1 у начатой */
export interface SagaPart { item: DiscoverItem, date: string | null, out: boolean, watched: boolean, progress: number }
/** total и watched считают вышедшие части; next: null — просмотрено всё, что вышло */
export interface Saga { id: string, name: string, posterUrl: string | null, backdropUrl: string | null, total: number, watched: number, next: SagaPart | null }
/** Только в разделе «Фильмы»: сначала начатые */
export interface Explore { sagas?: Saga[] }
/** GET /api/sagas/{id} */
export interface SagaDetail extends Saga { parts: SagaPart[] }

// ─── «Напомнить, что было» ───

/** Когда человек смотрел тайтл в последний раз, если до этой серии ему есть что вспомнить; иначе null */
export interface PlayTarget { recall?: string | null }
/** GET /api/titles/{id}/recall → до четырёх последних досмотренных серий перед местом остановки, последняя — первой. Нечего вспомнить — 404.
 *  Названия ещё не начатой серии в target нет: это тоже спойлер */
export interface Recall { target: PlayTarget, episodes: Episode[] }

// ─── Вход без провайдера, части сервера, безопасность ───

/** Их включает владелец в .env: по умолчанию входят только через провайдера.
 *  POST /api/auth/demo { name?, platform? } → { token } и cookie: каждый раз отдельный гость, через сутки он исчезает со всем своим.
 *  POST /api/auth/local { login, password, name?, platform? } → то же; неверно — 401 wrong_login */
export interface AuthMethods { demo?: boolean, local?: boolean }

// ─── Свои аккаунты ───

/** Имя и пароль на этом сервере: включены там, где нет провайдера (DALYCINEMA_LOCAL_AUTH). Вход — тот же POST /api/auth/local.
 *  POST /api/auth/setup NewAccount → { token } и cookie: первый администратор пустого сервера; он уже есть — 409 already_set_up
 *  POST /api/invites/{code}/account NewAccount → то же: аккаунт сразу с доступом из приглашения
 *  PUT /api/me/password { current, password } → 204: остальные входы закрываются
 *  POST /api/admin/users/{id}/password-link → { url, expiresAt }: одноразовая ссылка на /password/{code}, живёт двое суток
 *  GET /api/auth/link/{code} → PasswordLink; POST { login?, password } → { token } и cookie */
export interface AuthMethods { accounts?: boolean, /** На сервере ещё никого: первый вошедший станет администратором */ setup?: boolean }
export interface NewAccount { name?: string, login: string, password: string, /** Язык названий и описаний — только при первом запуске */ language?: string }
export interface PasswordLink { serverName: string, name: string, /** null — имени для входа ещё нет, его придумают здесь */ login: string | null }
export interface Me { /** Имя для входа; null — человек входит через провайдера */ login?: string | null }
export interface PersonRow { login?: string | null }

/** DELETE /api/me → 204: человек и всё его; единственному администратору — 409 last_admin */
export interface Me {
  /** Какие части сервера работают. Нет поля — все; выключенная отвечает 404 */
  features?: {
    downloads: boolean
    requests: boolean
    /** TMDB, AniList и остальные: без них нет сезонов, расписания и переноса списков */
    catalogs?: boolean
    /** Есть что показать в разделе «Аниме» */
    anime?: boolean
  }
  /** Нет поля — сервер удалять аккаунт не умеет */
  canDelete?: boolean
  /** Есть жалобы и блокировка */
  safety?: boolean
  /** Можно «Сообщить о проблеме», и кто это прочтёт: администратор сервера или ещё и разработчики. Гостю — null */
  problems?: 'server' | 'developers' | null
  /** Ошибки приложения отправлять через POST /api/errors: включил администратор. Действует, пока человек не выключил shareProblems */
  errors?: boolean
  /** Временный гость: до accessUntil */
  guest?: boolean
}
export type ReportReason = 'spam' | 'abuse' | 'sexual' | 'other'
/** POST /api/reports → 204; text — сообщение, о котором речь */
export interface ReportBody { userId: string, roomId?: string, text?: string, reason: ReportReason, note?: string }
/** GET /api/blocks → Blocked[]; PUT | DELETE /api/blocks/{userId} → 204. Сообщения, реакции и стикеры заблокированного сервер
 *  не присылает; дружить, звать и советовать он не может */
export interface Blocked { id: string, name: string, avatarUrl?: string | null }
/** GET /api/admin/reports?all=true; POST /api/admin/reports/{id}/resolve → 204 */
export interface Report {
  id: string
  by: { id: string, name: string }
  /** blocked — вход на сервер ему уже закрыт */
  about: { id: string, name: string, avatarUrl?: string | null, blocked: boolean }
  reason: ReportReason
  text: string | null
  note: string | null
  at: string
  resolvedAt: string | null
  resolvedBy: string | null
}
/** Шаг перед проблемой: вид экрана (`player`) или ответ сервера с ошибкой (`GET /api/titles/42 502`; 0 — нет связи). ago — секунд назад */
export interface Step { ago: number, kind: 'screen' | 'api', what: string }
/** Где случилось: screen — вид экрана, а не адрес; app — версия приложения, систему сайт не шлёт */
export interface ProblemPlace { screen?: string, app?: string, system?: string, trail?: Step[] }
/** POST /api/problems → 204. shot — снимок экрана в base64, если человек его приложил */
export interface ProblemBody extends ProblemPlace { text: string, shot?: string }
/** Строка стека: первой — где упало. file — `_nuxt/x.js` или `Player.kt`, module — класс */
export interface FailureFrame { /** Apple: адрес и чей это код — имена Sentry найдёт по dSYM */ address?: number, image?: { name: string, uuid: string, base: number }, file?: string, module?: string, function?: string, line?: number, column?: number }
/** POST /api/errors → 204: ошибка приложения. Выключено — сервер её забудет */
export interface FailureBody extends ProblemPlace { kind: string, message?: string, frames?: FailureFrame[], /** Приложение закрылось само */ crash?: boolean }
/** outgoing — текст без людей, адресов и названий: только он покидает сервер */
export interface Problem {
  id: string
  by: { id: string, name: string }
  text: string
  outgoing: string
  screen: string | null
  platform: string
  app: string
  system: string | null
  server: string
  trail: Step[]
  /** Есть снимок: GET /api/admin/problems/{id}/shot */
  shot: boolean
  at: string
  /** Ушло разработчикам */
  sentAt: string | null
  /** Ещё уйдёт само */
  waiting: boolean
  resolvedAt: string | null
}
/** GET /api/admin/problems?all=true; POST /api/admin/problems/{id}/resolve → 204 */
export interface Problems { items: Problem[], /** «владелец/репозиторий» для issue */ repository: string | null }
/** Слова, которые в чате комнат закрываются звёздочками, по одному в строке; пусто — ничего не закрываем */
export interface ServerSettings { chatWords?: string }

// ─── Сезон и итоги года ───

/** Полка season: кино под время года — Новый год, зима, День святого Валентина, лето, Хэллоуин. Вне сезона её нет.
 *  tabs — та же подборка по настроению: остальные берут по /explore/{id}. Первая — сама полка */
export interface ExploreShelf { tabs?: { id: string, title: string }[] | null }

/** GET /api/recap/years → number[]: за какие годы есть что показать, свежий первым
 *  GET /api/recap/{year}?tz=Europe/Berlin → Recap; смотрел слишком мало — 404
 *  PUT /api/recap/{year}/seen → 204: посмотрел или закрыл, с главной приглашение уходит */
export interface Recap { year: number, title: string, cards: RecapCard[], /** идёт сезон: чем закончить — полкой /explore/season */ season: string | null }
/** Слова все от сервера, на языке человека: новая карточка появляется без обновления приложений.
 *  look: cover — обложка; fact — крупное число или название; list — тайтлы с подписями; bars — доли; finale — итог, которым делятся */
export interface RecapCard {
  id: string
  look: 'cover' | 'fact' | 'list' | 'bars' | 'finale'
  /** Мелко, над главным */ top: string
  value: string
  text: string | null
  /** Кадр во весь экран */ art: ImageUrl | null
  items: { titleId: string, title: string, poster: ImageUrl | null, note: string | null }[]
  bars: { name: string, /** 0…1 от самой длинной */ share: number, note: string }[]
  facts: { name: string, value: string }[]
  /** Сначала вопрос, ответ — сама карточка */ guess: { question: string, options: string[], answer: number } | null
}
/** С 15 декабря до конца января, пока не посмотрел и не закрыл */
export interface Home { recap?: { year: number, title: string, text: string, art: ImageUrl | null } | null }

// ─── Приложения ───

/** GET /api/apps — без входа. Файл для Android один на телефон, планшет и телевизор, у шлема Meta Quest — свой */
export interface AppsInfo { apps: AppFile[], /** страница в App Store; null — для iPhone, iPad и Apple TV предложить нечего */ appStore: string | null }
/** Сам файл — GET /api/apps/{file}, тоже без входа и с докачкой (Range).
 *  Короткие адреса без /api — /apk, /quest, /windows, /mac: 302 на последний файл, а пока его нет — на страницу /apps */
export interface AppFile {
  platform: 'android' | 'quest' | 'windows' | 'macos'
  /** «1.10» новее «1.9» */ version: string
  /** Номер сборки, до 18 цифр: сравнивать как число, у равных версий новее большая */ build: string
  sizeBytes: number
  file: string
  publishedAt: string
  /** Самая старая система: «8.0», «69», «10», «15» */ minOs: string
  /** Сумма файла, строчными буквами. Приложение сверяет с ней скачанное; старый сервер её не присылает */ sha256?: string | null
  /** Подпись выпуска, base64: RSA PKCS#1 v1.5 с SHA-256 над «имя\nsha256». Без неё приложение для Windows себя не обновит */ signature?: string | null
}
/** По последней сборке на систему: из папки сервера или из выпусков на GitHub, `releases` — «владелец/репозиторий» */
export interface SystemInfo {
  apps?: { dir: string, items: AppFile[], releases?: string | null }
  /** Вышла версия новее той, что работает */ update?: { version: string, url: string, publishedAt: string } | null
}

// ─── Одни настройки на всех устройствах ───
//
// Всё, что человек выбирает для себя, лежит в аккаунте. На устройстве остаётся то, что про само устройство: громкость,
// разрешение на уведомления, загрузки «только по Wi-Fi». Правила — docs/decisions.md, «Настройки общие для всех устройств»

/** Улучшение аниме. Что устройство не тянет, оно понижает у себя и в аккаунт об этом не пишет */
export interface UpscaleSettings { mode: 'off' | 'auto' | 'light' | 'fine' | 'max', clean: boolean }
export interface TogetherSettings { stickers: boolean, stickerSound: boolean, /** последние слова чата поверх видео */ chatOver: boolean }
export interface Settings { upscale?: UpscaleSettings, together?: TogetherSettings }
/** То, что меняем: только тронутые поля, иначе затрём выбор с другого устройства */
export type SettingsPatch = { [K in keyof Settings]?: Settings[K] extends unknown[] | string | number | boolean | null | undefined ? Settings[K] : Partial<Settings[K]> }

// ─── DalyHub ───
//
// Дом для всех приложений Daly: один вход, общий домашний компьютер, друзья. Без него всё работает по-своему

/** Есть Хаб — oidc.name это имя дома, и кнопка входа ведёт туда. Старый сервер поля не присылает */
export interface AuthMethods { hub?: { name: string, url: string } | null }
/** Компьютер, привязанный к Хабу. homeNetwork — владелец пустил запросы в домашнюю сеть */
export interface HubComputer { name: string, online: boolean, homeNetwork: boolean }
/** Вместо здешнего агента. known: false — Хаб не ответил; computer: null — компьютера там ещё нет */
export interface HubAgent { name: string, url: string, known: boolean, computer: HubComputer | null }
/** У администратора — общий компьютер сервера, у человека — его основной. null — Хаба нет или человек вошёл не через него */
export interface HomeAgentState { hub?: HubAgent | null }
export interface OwnAgents { hub?: HubAgent | null }

/** GET /api/admin/hub. source: env — подключён настройками сервера, и менять его нужно там (409 hub_by_env).
 *  POST /api/admin/hub/pair { url, code, internalUrl? } → HubState: 400 bad_url, 400 bad_code, 502 hub_unreachable.
 *  POST /api/admin/hub/move { from } → HubMoved: 409 hub_too_old. DELETE /api/admin/hub?moveBack=true → 204 */
export interface HubState {
  connected: boolean
  source: 'env' | 'code' | null
  /** silent — последний раз не ответил, denied — нас больше не признаёт */
  hub: { name: string, url: string, pairedAt: string, lastSeenAt: string | null, state: 'ok' | 'silent' | 'denied' } | null
  /** Прежние центры входа, у которых здесь остались люди. known — скольких Хаб уже знает, null — спросить не вышло;
   *  conflicts — у скольких из них здесь уже есть второй аккаунт */
  former: { issuer: string, people: number, known: number | null, conflicts: number }[]
  /** Кого уже перевели: их и вернёт moveBack */
  moved: { issuer: string, people: number, at: string }[]
  /** Компьютеры Хаба: own здесь всегда null. Весь null — Хаб не ответил */
  agent: { own: HubComputer | null, shared: HubComputer | null } | null
}
/** left — Хаб их не знает, conflicts — у них уже есть второй аккаунт: ни тех, ни других не трогаем */
export interface HubMoved { moved: number, left: number, conflicts: number }

/** Друзья не видят, что человек делает сейчас, и это не попадает в то, что видят о нём другие. Один флаг на все приложения Daly */
export interface Settings { privateSession?: boolean }
/** Предел возраста из Хаба действует вместе со здешним: строже — тот, что меньше. hubClosed — доступ закрыли в Хабе */
export interface PersonRow { hubMaxAge?: number | null, hubClosed?: boolean }

/** GET /api/titles/{id}/soundtrack → { soundtrack }: альбом или плейлист в DalyWave, если музыка живёт в том же Хабе */
export interface Soundtrack { id: string, playlist: boolean, title: string, artist: string | null, year: number | null, trackCount: number | null, appUrl: string | null, webUrl: string }

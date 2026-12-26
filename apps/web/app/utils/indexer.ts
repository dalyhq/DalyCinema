// Описание источника: форма админки ↔ тело запроса ↔ текст JSON для переноса
import type { IndexerConfig, IndexerField, IndexerFilter, IndexerFieldName, IndexerKind } from '~/api/types'

export const KINDS: IndexerKind[] = ['html', 'json', 'rss', 'torznab']
export const FIELDS: IndexerFieldName[] = ['title', 'link', 'details', 'size', 'seeders', 'leechers', 'published']

export interface IndexerSpec { name: string, kind: IndexerKind, url: string, config: IndexerConfig | null }
type Rule = Required<IndexerField>
export interface IndexerForm {
  name: string
  kind: IndexerKind
  url: string
  rows: string
  fields: Record<IndexerFieldName, Rule>
  /** Ссылка на странице раздачи */
  pageLink: Rule
  /** «Имя: значение» по строкам */
  headers: string
  categories: { movie: string, series: string, anime: string }
  method: 'get' | 'post'
  body: string
  charset: string
  /** Числа — текстом, как в полях; пусто — по умолчанию */
  pages: { max: string, start: string, step: string }
  delay: string
  login: string
  filter: Required<IndexerFilter>[]
  auth: AuthForm
}
/** Вход на сайт: имена полей логина и пароля отдельно, остальные — «имя: значение» по строкам */
export interface AuthForm { url: string, user: string, pass: string, extra: string, check: string }
export const emptyFilter = (): Required<IndexerFilter> => ({ select: '', attr: '', regex: '', not: false })
const text = (n?: number) => (n == null ? '' : String(n))
const whole = (s: string) => (/^\d+$/.test(s.trim()) ? Number(s) : undefined)

/** «Имя: значение» по строкам; имя — без пробелов и двоеточий */
const pairs = (s: string): Record<string, string> => Object.fromEntries(s.split('\n').map(l => /^\s*([^:\s]+)\s*:\s*(.+?)\s*$/.exec(l)).filter(m => !!m).map(m => [m[1]!, m[2]!]))
const lines = (o: Record<string, string>) => Object.entries(o).map(([k, v]) => `${k}: ${v}`).join('\n')

function authToForm(a?: IndexerConfig['auth']): AuthForm {
  const rest = { ...a?.fields }
  const take = (v: string) => { const k = Object.keys(rest).find(x => rest[x] === v) ?? ''; Reflect.deleteProperty(rest, k); return k }
  return { url: a?.url ?? '', user: take('{username}'), pass: take('{password}'), extra: lines(rest), check: a?.check ?? '' }
}
/** Адрес убрали — входить некуда, весь блок не нужен */
function formToAuth(f: AuthForm): IndexerConfig['auth'] {
  if (!f.url.trim()) return undefined
  const [user, pass] = [f.user.trim(), f.pass.trim()]
  return { url: f.url.trim(), fields: { ...(user && { [user]: '{username}' }), ...(pass && { [pass]: '{password}' }), ...pairs(f.extra) }, ...filled({ check: f.check }) }
}

const rule = (f?: IndexerField): Rule => ({ select: f?.select ?? '', attr: f?.attr ?? '', regex: f?.regex ?? '', template: f?.template ?? '' })
/** Без пустых значений; совсем пустое — undefined */
function filled<T extends object>(o: T): Partial<T> | undefined {
  const kept = Object.entries(o).filter(([, v]) => (typeof v === 'string' ? v.trim() : v != null))
  return kept.length ? Object.fromEntries(kept.map(([k, v]) => [k, typeof v === 'string' ? v.trim() : v])) as Partial<T> : undefined
}

export function specToForm(s: IndexerSpec): IndexerForm {
  const c = s.config
  return {
    name: s.name, kind: s.kind, url: s.url, rows: c?.rows ?? '',
    fields: Object.fromEntries(FIELDS.map(f => [f, rule(c?.fields[f])])) as IndexerForm['fields'],
    pageLink: rule(c?.details?.link),
    headers: lines(c?.headers ?? {}),
    categories: { movie: c?.categories?.movie ?? '', series: c?.categories?.series ?? '', anime: c?.categories?.anime ?? '' },
    method: c?.method ?? 'get', body: c?.body ?? '', charset: c?.charset ?? '',
    pages: { max: text(c?.pages?.max), start: text(c?.pages?.start), step: text(c?.pages?.step) },
    delay: text(c?.delayMs), login: c?.login ?? '',
    filter: (Array.isArray(c?.filter) ? c.filter : []).map(f => ({ ...emptyFilter(), ...f })),
    auth: authToForm(c?.auth),
  }
}

export function formToSpec(f: IndexerForm): IndexerSpec {
  const base = { name: f.name.trim(), kind: f.kind, url: f.url.trim() }
  if (f.kind === 'torznab') return { ...base, config: null }
  const headers = pairs(f.headers)
  const auth = f.kind === 'rss' ? undefined : formToAuth(f.auth)
  const link = filled(f.pageLink)
  const max = whole(f.pages.max) ?? 1
  const filter = f.filter.map(({ not, ...x }) => ({ ...filled(x), ...(not && { not }) })).filter(x => x.select || x.attr || x.regex)
  return { ...base, config: {
    ...(f.kind !== 'rss' ? filled({ rows: f.rows }) : undefined),
    fields: filled(Object.fromEntries(FIELDS.map(n => [n, filled(f.fields[n])]))) ?? {},
    ...(link && { details: { link } }),
    ...(Object.keys(headers).length && { headers }), ...filled({ categories: filled(f.categories), charset: f.charset, login: f.kind === 'html' ? f.login : '', delayMs: whole(f.delay) }),
    ...(f.method === 'post' && { method: 'post' as const, ...filled({ body: f.body }) }),
    ...(max > 1 && { pages: { max, start: whole(f.pages.start) ?? 1, step: whole(f.pages.step) ?? 1 } }),
    ...(filter.length && { filter }),
    ...(auth && { auth }),
  } }
}

/** Страниц несколько, а номеру некуда встать */
export const pageMissing = (s: IndexerSpec) => (s.config?.pages?.max ?? 1) > 1 && !`${s.url}${s.config?.body ?? ''}`.includes('{page}')

/** Форма входа описана не до конца: не сказано, куда писать логин и пароль */
export function authMissing(s: IndexerSpec) {
  const values = Object.values(s.config?.auth?.fields ?? {}).join(' ')
  return !!s.config?.auth && !(values.includes('{username}') && values.includes('{password}'))
}

/** Хватает ли правил, чтобы разобрать ответ */
export function specReady(s: IndexerSpec): boolean {
  const f = s.config?.fields ?? {}
  return !!s.url && !pageMissing(s) && !authMissing(s) && (s.kind === 'torznab' || s.kind === 'rss' || (!!f.title && !!(f.link || f.details)))
}

/** Текст, вставленный человеком: null — это не описание источника */
export function parseSpec(text: string): IndexerSpec | null {
  let v: Partial<IndexerSpec>
  try { v = JSON.parse(text) }
  catch { return null }
  if (!v || typeof v.url !== 'string' || !KINDS.includes(v.kind!)) return null
  if (v.kind !== 'torznab' && typeof v.config?.fields !== 'object') return null
  // Через форму: лишнее отпадает, недостающее становится пустым
  return formToSpec(specToForm({ name: typeof v.name === 'string' ? v.name : '', kind: v.kind!, url: v.url, config: v.config ?? null }))
}

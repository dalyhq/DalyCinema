// Настройки плагина: описание полей из него самого ↔ форма админки ↔ тело PATCH
import type { Plugin, PluginSetting, PluginValue } from '~/api/types'

/** Число — текстом, как в поле; список — строками через перевод; секрет всегда пустой: сохранённое сервер не отдаёт */
export type PluginForm = Record<string, string | boolean | string[]>
export type PluginIssue = 'required' | 'number' | 'range'
type Saved = Record<string, PluginValue | null | undefined>
const text = (v: PluginValue | null | undefined) => (v == null ? '' : Array.isArray(v) ? v.join('\n') : String(v))
const lines = (s: string) => s.split('\n').map(x => x.trim()).filter(Boolean)
/** «2,5» пишут не реже, чем «2.5» */
const num = (s: string) => (s.trim() ? Number(s.trim().replace(',', '.')) : null)

/** Переключатель и выбор показывают то, что действует; у остальных значение по умолчанию — подсказка в пустом поле */
export function pluginForm(settings: PluginSetting[], saved: Saved): PluginForm {
  return Object.fromEntries(settings.map((s) => {
    const v = saved[s.key]
    if (s.kind === 'switch') return [s.key, (v ?? s.default ?? false) === true]
    if (s.kind === 'choice') { const x = v ?? s.default; return [s.key, s.many ? (Array.isArray(x) ? [...x] : []) : text(x)] }
    return [s.key, s.kind === 'secret' ? '' : text(v)]
  }))
}

/** Настройки, которые сейчас уместны: условие `when` смотрит на то, что выбрано в форме */
export function pluginShown(settings: PluginSetting[], form: PluginForm): PluginSetting[] {
  return settings.filter(({ when }) => {
    if (!when) return true
    const other = settings.find(x => x.key === when.key)
    const now = form[when.key]
    if (!other || now === undefined) return true
    const used = typeof now === 'string' && !now.trim() ? text(other.default) : Array.isArray(now) ? now.join('\n') : typeof now === 'string' && other.kind === 'number' ? String(num(now)) : String(now)
    return used === text(when.is)
  })
}

const value = (s: PluginSetting, v: string | string[]): PluginValue => (Array.isArray(v) ? v : s.kind === 'number' ? num(v) ?? '' : s.kind === 'list' ? (lines(v).length ? lines(v) : '') : v.trim())
/** Только изменённое; пустая строка убирает сохранённое */
export function pluginChanges(settings: PluginSetting[], saved: Saved, form: PluginForm, dropped: string[] = []): Record<string, PluginValue> {
  const was = pluginForm(settings, saved)
  const out: Record<string, PluginValue> = {}
  for (const s of pluginShown(settings, form)) {
    const v = form[s.key]
    if (v === undefined) continue
    if (typeof v === 'boolean') { if (v !== was[s.key]) out[s.key] = v; continue }
    if (s.kind === 'secret') { if (dropped.includes(s.key)) out[s.key] = ''; else if (String(v).trim()) out[s.key] = String(v).trim(); continue }
    const now = value(s, v)
    if (text(now) !== text(value(s, was[s.key] as string | string[]))) out[s.key] = now
  }
  return out
}
/** Вся форма целиком: так её ждёт страница плагина */
export const pluginValues = (settings: PluginSetting[], form: PluginForm): Record<string, PluginValue> => Object.fromEntries(pluginShown(settings, form).map((s) => { const v = form[s.key]!; return [s.key, typeof v === 'boolean' ? v : value(s, v)] }))

/** Что мешает сохранить: обязательное пусто, а подставить нечего, вместо числа текст или число вне пределов */
export function pluginIssues(settings: PluginSetting[], form: PluginForm, hasSecrets: string[], dropped: string[] = []): Record<string, PluginIssue> {
  const out: Record<string, PluginIssue> = {}
  for (const s of pluginShown(settings, form)) {
    const v = form[s.key]
    if (typeof v === 'boolean') continue
    const kept = s.kind === 'secret' ? hasSecrets.includes(s.key) && !dropped.includes(s.key) : text(s.default) !== ''
    if (Array.isArray(v) ? !v.length : !v?.trim()) { if (s.required && !kept && !s.personal) out[s.key] = 'required'; continue }
    if (s.kind !== 'number') continue
    const n = num(v as string)!
    if (!Number.isFinite(n)) out[s.key] = 'number'
    else if ((s.min != null && n < s.min) || (s.max != null && n > s.max)) out[s.key] = 'range'
  }
  return out
}

/** Сохранённых настроек плагину не хватает: включать рано */
export const pluginLacks = (p: { settings: PluginSetting[], values: Saved, hasSecrets: string[] }) => Object.keys(pluginIssues(p.settings, pluginForm(p.settings, p.values), p.hasSecrets)).length > 0

/** Подряд идущие настройки с общим заголовком */
export function pluginGroups(settings: PluginSetting[]): { name: string | null, items: PluginSetting[] }[] {
  const out: { name: string | null, items: PluginSetting[] }[] = []
  for (const s of settings) {
    const name = s.group || null
    const g = out.find(x => x.name === name)
    if (g) g.items.push(s)
    else out.push({ name, items: [s] })
  }
  return out
}

/** Адрес из описания плагина чужой: ссылкой становится только обычный сайт */
export const webLink = (url?: string | null) => (url && /^https?:\/\//i.test(url) ? url : null)

/** Состояние одним взглядом: что важнее сказать первым */
export type PluginMood = 'rests' | 'failed' | 'lacks' | 'update' | 'off' | 'works'
export function pluginMood(p: Pick<Plugin, 'settings' | 'values' | 'hasSecrets' | 'enabled' | 'lastError' | 'restingUntil' | 'update'>, now = Date.now()): PluginMood {
  if (p.enabled && p.restingUntil && Date.parse(p.restingUntil) > now) return 'rests'
  if (p.enabled && p.lastError) return 'failed'
  if (pluginLacks(p)) return 'lacks'
  if (p.update) return 'update'
  return p.enabled ? 'works' : 'off'
}
export const MOOD_ICONS: Record<PluginMood, string> = { rests: 'ph:moon', failed: 'ph:warning-circle', lacks: 'ph:wrench', update: 'ph:arrow-circle-up', off: 'ph:pause-circle', works: 'ph:check-circle' }

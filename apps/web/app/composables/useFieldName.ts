/** Поле из журнала действий или файла настроек — словами: 'limits.streams' → «Экранов сразу» */
export function useFieldName() {
  const { t, te, locale } = useI18n()
  const field = (path: string) => {
    const id = path.replaceAll('.', '_')
    for (const key of [`srv.field.${id}`, `cfg.f.${id}.name`]) if (te(key)) return t(key)
    // Незнакомое вложенное поле называем по последнему слову
    const last = `srv.field.${path.split('.').at(-1)}`
    return te(last) ? t(last) : path
  }
  const value = (v: unknown, of = ''): string => {
    if (v == null || v === '') return t('srv.nothing')
    if (typeof v === 'boolean') return t(v ? 'srv.yes' : 'srv.no')
    if (Array.isArray(v)) return v.length ? v.map(x => value(x, of)).join(', ') : t('srv.nothing')
    if (typeof v === 'object') return JSON.stringify(v)
    // У значений свои слова: высота — 1080p, возраст — 12+, права ключа и названия настроек
    if (/height$/i.test(of) && typeof v === 'number') return `${v}p`
    if (/maxAge$/.test(of) && typeof v === 'number') return `${v}+`
    if (of === 'scopes' && te(`srv.scope.${String(v)}`)) return t(`srv.scope.${String(v)}`)
    if (of === 'settings') return String(v).split(/,\s*/).map(field).join(', ')
    if (typeof v === 'number') return v.toLocaleString(locale.value)
    if (/^\d{4}-\d\d-\d\dT/.test(String(v))) return new Date(String(v)).toLocaleDateString(locale.value, { day: 'numeric', month: 'long', year: 'numeric' })
    return te(`role.${String(v)}`) ? t(`role.${String(v)}`) : String(v)
  }
  return { field, value }
}

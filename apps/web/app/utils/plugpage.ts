import type { PluginPage } from '~/api/types'

/** Страницы плагинов, которые уже открывали: до закрытия вкладки */
export const PAGES = new Map<string, PluginPage>()
export const pagePlace = (id: string, p: { path: string, q?: string, page?: number }) => [id, p.path, p.q ?? '', p.page ?? 1].join('\n')

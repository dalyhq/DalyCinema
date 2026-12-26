// «Без спойлеров»: что прячем. Чистая логика — проверяется bun test
import type { Episode } from '~/api/types'

/** Просмотренное и начатое человек уже видел */
export const isUnseen = (e: Pick<Episode, 'watched' | 'positionMs'>) => !e.watched && !(e.positionMs > 0)
/** Подпись пункта плейлиста: «S1E2 · Название» → «S1E2» */
export const bareNote = (note?: string | null) => note?.replace(/^(S\d+E\d+) · .+$/s, '$1')

import type { TitleCard } from '~/api/types'

/** Сети улучшения учились на рисованном: живому кино они вредят. Жанр приходит на языке библиотеки */
export const isDrawn = (t: Pick<TitleCard, 'anime' | 'genres'>) => !!t.anime || t.genres.some(g => /мульт|animat|анімац|анимац|cartoon/i.test(g))

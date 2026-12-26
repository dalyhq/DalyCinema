/** Кадр: как есть, на весь экран с обрезкой, насильно 16:9 или 4:3 — когда файл размечен неверно */
export const FITS = ['auto', 'cover', 'r169', 'r43'] as const
export type Fit = (typeof FITS)[number]
export const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2]

/** «18:40» — когда день и так понятен */
export const timeOf = (iso: string, locale: string) => new Date(iso).toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' })
/** «22 дек., 18:40:07» — строка журнала */
export const stamp = (iso: string, locale: string) => new Date(iso).toLocaleString(locale, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit', second: '2-digit' })
/** Дни в графиках сервер считает по времени смотрящего */
export const myZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone
/** Сервер отвечает со строчной буквы, а у нас это отдельная фраза */
export const sentence = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

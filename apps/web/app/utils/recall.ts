// «Напомнить, что было»: чистая логика — проверяется bun test
const LONG = 14 * 86_400_000

/** За две недели сериал успевает забыться: кнопка становится заметнее */
export const isLongAgo = (at: string, now = Date.now()) => now - Date.parse(at) > LONG
/** На какой минуте остановились: первая минута — первая, а не нулевая */
export const minuteOf = (ms: number) => Math.floor(ms / 60_000) + 1

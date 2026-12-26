/** Свежие строки журнала к уже показанным: новые сверху, повторы убираем */
export function joinFresh<T>(fresh: T[], shown: T[], id: (x: T) => string, max = 1000): T[] {
  const known = new Set(shown.slice(0, 300).map(id))
  return [...fresh.filter(x => !known.has(id(x))), ...shown].slice(0, max)
}

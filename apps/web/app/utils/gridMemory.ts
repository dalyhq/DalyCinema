// Последние сетки каталога: «назад» возвращает на то же место без новой загрузки
interface Kept { items: unknown[], next: string | number | null, total: number | null }
const KEEP_MS = 10 * 60_000
const kept = new Map<string, Kept & { at: number }>()
export const gridMemory = { get: (key: string): Kept | undefined => { const k = kept.get(key); return k && Date.now() - k.at < KEEP_MS ? k : undefined } }
export function keepGrid(key: string, v: Kept) {
  kept.delete(key)
  kept.set(key, { ...v, at: Date.now() })
  if (kept.size > 6) kept.delete(kept.keys().next().value!)
}

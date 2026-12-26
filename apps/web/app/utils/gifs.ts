import type { GifAccess, Sticker } from '~/api/types'
// Гифки KLIPY: разбор ответа и адреса запросов. Служба просит не менять ни адреса картинок, ни порядок. Проверяется bun test
export type GifKind = 'gifs' | 'stickers'
/** Гифка в руках: как стикер, но с маленькой картинкой для лотка и именем для отметки «поделились» */
export interface Gif extends Sticker { slug: string, thumb: string, kind: GifKind, /** по какому запросу нашли */ q: string }
export const isGif = (s: Sticker): s is Gif => 'slug' in s

interface File { url: string, width: number, height: number, size: number }
type Files = Partial<Record<'hd' | 'md' | 'sm' | 'xs', Partial<Record<'webp' | 'gif', File>>>>
export interface KlipyPage { result: boolean, data?: { data?: { slug: string, title?: string, file?: Files }[], has_next?: boolean } }

const HEAVY = 3_000_000
export function readGifs(page: KlipyPage, kind: GifKind, q: string): Gif[] {
  return (page.data?.data ?? []).flatMap(({ slug, title, file = {} }) => {
    const thumb = file.sm?.webp ?? file.xs?.webp ?? file.sm?.gif ?? file.xs?.gif
    // На кадр — крупную, но не такую, что доедет после самой шутки
    const big = [file.md?.webp, file.hd?.webp, file.md?.gif, file.hd?.gif].filter(f => f && f.size <= HEAVY).sort((a, b) => a!.size - b!.size)[0] ?? thumb
    return thumb && big ? [{ id: big.url, name: title ?? '', imageUrl: big.url, width: big.width, height: big.height, mine: false, slug, thumb: thumb.url, kind, q }] : []
  })
}
export function gifUrl(a: GifAccess, kind: GifKind, q: string, page: number, country: string) {
  const p = new URLSearchParams({ page: String(page), per_page: '24', customer_id: a.who, content_filter: a.filter, locale: country, format_filter: 'webp,gif', ...(q && { q }) })
  return `${a.api}/${kind}/${q ? 'search' : 'trending'}?${p}`
}

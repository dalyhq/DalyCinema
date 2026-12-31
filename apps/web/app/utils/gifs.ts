import type { GifAccess, Sticker } from '~/api/types'
// Гифки KLIPY: разбор ответа и адреса запросов. Служба просит не менять ни адреса картинок, ни порядок. Проверяется bun test
export type GifKind = 'gifs' | 'stickers' | 'clips'
/** Гифка в руках: как стикер, но с маленькой картинкой для лотка и именем для отметки «поделились» */
export interface Gif extends Sticker { slug: string, thumb: string, kind: GifKind, /** по какому запросу нашли */ q: string, /** чей звук положили поверх */ voice?: string }
export const isGif = (s: Sticker): s is Gif => 'slug' in s

interface File { url: string, width: number, height: number, size: number }
type Files = Partial<Record<'hd' | 'md' | 'sm' | 'xs', Partial<Record<'webp' | 'gif', File>>>>
/** У клипов ответ другой: по одному адресу на вид файла, размеры отдельно, веса нет */
type Clip = Partial<Record<'mp4' | 'webp' | 'gif', string>>
interface Item { slug: string, title?: string, file?: Files | Clip, file_meta?: Partial<Record<'mp4' | 'webp' | 'gif', { width: number, height: number }>> }
export interface KlipyPage { result: boolean, data?: { data?: Item[], has_next?: boolean } }

const HEAVY = 3_000_000
export function readGifs(page: KlipyPage, kind: GifKind, q: string): Gif[] {
  if (kind === 'clips') return (page.data?.data ?? []).flatMap(({ slug, title, file, file_meta: meta }) => {
    const { mp4, webp, gif } = (file ?? {}) as Clip
    const still = webp ?? gif
    const { width, height } = meta?.mp4 ?? meta?.webp ?? meta?.gif ?? { width: 16, height: 9 }
    return mp4 && still ? [{ id: still, name: title ?? '', imageUrl: still, clipUrl: mp4, width, height, mine: false, slug, thumb: still, kind, q }] : []
  })
  return (page.data?.data ?? []).flatMap(({ slug, title, file: any }) => {
    const file = (any ?? {}) as Files
    const thumb = file.sm?.webp ?? file.xs?.webp ?? file.sm?.gif ?? file.xs?.gif
    // На кадр — крупную, но не такую, что доедет после самой шутки
    const big = [file.md?.webp, file.hd?.webp, file.md?.gif, file.hd?.gif].filter(f => f && f.size <= HEAVY).sort((a, b) => a!.size - b!.size)[0] ?? thumb
    return thumb && big ? [{ id: big.url, name: title ?? '', imageUrl: big.url, width: big.width, height: big.height, mine: false, slug, thumb: thumb.url, kind, q }] : []
  })
}
export function gifUrl(a: GifAccess, kind: GifKind, q: string, page: number, country: string) {
  const p = new URLSearchParams({ page: String(page), per_page: '24', customer_id: a.who, content_filter: a.filter, locale: country, format_filter: kind === 'clips' ? 'mp4,webp,gif' : 'webp,gif', ...(q && { q }) })
  return `${a.api}/${kind}/${q ? 'search' : 'trending'}?${p}`
}

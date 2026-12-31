import { describe, expect, test } from 'bun:test'
import { gifUrl, readGifs } from '../app/utils/gifs'

const file = (n: string, size: number, width = 400) => ({ url: `https://static.klipy.com/${n}`, width, height: 200, size })
describe('гифки KLIPY', () => {
  test('в лоток — маленькая, на кадр — самая лёгкая из крупных, адреса не тронуты', () => {
    const [g] = readGifs({ result: true, data: { data: [{ slug: 'cat', title: 'Кот', file: { hd: { webp: file('hd.webp', 288_000, 640) }, md: { webp: file('md.webp', 636_000) }, sm: { webp: file('sm.webp', 117_000, 220) } } }] } }, 'gifs', 'кот')
    expect(g).toMatchObject({ id: 'https://static.klipy.com/hd.webp', width: 640, thumb: 'https://static.klipy.com/sm.webp', slug: 'cat', q: 'кот' })
  })
  test('всё крупное слишком тяжёлое — летит маленькая; без картинок — пропуск; пустой ответ — пусто', () => {
    const got = readGifs({ result: true, data: { data: [{ slug: 'a', file: { hd: { gif: file('hd.gif', 9_000_000) }, xs: { gif: file('xs.gif', 60_000, 90) } } }, { slug: 'b' }] } }, 'stickers', '')
    expect(got.map(g => g.id)).toEqual(['https://static.klipy.com/xs.gif'])
    expect(readGifs({ result: false }, 'gifs', '')).toEqual([])
  })
  test('клип: видео со звуком и немая картинка для лотка; без видео — пропуск', () => {
    const got = readGifs({ result: true, data: { data: [
      { slug: 'boat', title: 'Лодка', file: { mp4: 'https://static.klipy.com/a.mp4', gif: 'https://static.klipy.com/a.gif', webp: 'https://static.klipy.com/a.webp' }, file_meta: { mp4: { width: 1280, height: 592 }, webp: { width: 320, height: 148 } } },
      { slug: 'mute', file: { gif: 'https://static.klipy.com/b.gif' } },
      { slug: 'empty' },
    ] } }, 'clips', 'лодка')
    expect(got).toHaveLength(1)
    expect(got[0]).toMatchObject({ id: 'https://static.klipy.com/a.webp', clipUrl: 'https://static.klipy.com/a.mp4', width: 1280, height: 592, slug: 'boat', kind: 'clips' })
  })
  test('без слов — популярное, со словами — поиск', () => {
    const a = { api: 'https://api.klipy.com/api/v1/k', who: 'w', filter: 'high' } as const
    expect(gifUrl(a, 'gifs', '', 1, 'ru')).toStartWith('https://api.klipy.com/api/v1/k/gifs/trending?page=1&per_page=24&customer_id=w&content_filter=high&locale=ru')
    expect(new URL(gifUrl(a, 'stickers', 'кот & пёс', 2, 'us')).searchParams.get('q')).toBe('кот & пёс')
  })
})

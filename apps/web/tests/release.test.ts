import { expect, test } from 'bun:test'
import { pictureOf, qualityOf, sortReleases, tally, voicesOf } from '../app/utils/release'

test('ступень качества', () => {
  expect([2160, 1440, 1080, 900, 816, 720, 576, 360].map(height => qualityOf({ height }))).toEqual(['4K', '4K', '1080p', '1080p', '1080p', '720p', 'SD', 'SD'])
  expect(qualityOf({ height: null, sd: true })).toBe('SD')
  expect(qualityOf({ height: null, rip: 'BDRip' })).toBe('?')
})

test('подпись качества', () => {
  expect(pictureOf({ height: 2160, hdr: 'dv', rip: 'WEB-DL' })).toEqual(['4K', 'Dolby Vision', 'WEB-DL'])
  expect(pictureOf({ height: 900, rip: 'BDRip' })).toEqual(['900p', 'BDRip'])
  expect(pictureOf({ sd: true, rip: 'DVDRip' })).toEqual(['SD', 'DVDRip'])
  expect(pictureOf({})).toEqual([])
})

test('порядок и озвучки', () => {
  const rows = [{ id: 'a', score: 40, seeders: 240, sizeBytes: 1 }, { id: 'b', score: 95, seeders: 5, sizeBytes: 9 }, { id: 'c', score: 70, seeders: null, sizeBytes: 3 }]
  const ids = (by: 'best' | 'seeders' | 'size') => sortReleases(rows, by).map(r => r.id).join('')
  expect([ids('best'), ids('seeders'), ids('size')]).toEqual(['bca', 'abc', 'bca'])
  // Старый сервер оценок не присылает: порядок остаётся его
  expect(sortReleases(rows.map(r => ({ ...r, score: undefined })), 'best').map(r => r.id).join('')).toBe('abc')
  expect(voicesOf({ voice: 'dub', original: true, studios: ['Северные голоса'] })).toEqual(['k:dub', 'original', 's:Северные голоса'])
  // Осмотр нашёл то, чего в названии не было
  const inside = { state: 'checked' as const, subs: [], files: 1, audio: [{ voice: 'dub' as const, studio: 'Северные голоса', channels: 6, outer: false }, { voice: 'multi' as const, studio: 'Южные голоса', channels: 2, outer: false }] }
  expect(voicesOf({ voice: 'dub', studios: ['Северные голоса'], inside })).toEqual(['k:dub', 's:Северные голоса', 'k:multi', 's:Южные голоса'])
  expect(tally(['a', 'b', 'a']).get('a')).toBe(2)
})

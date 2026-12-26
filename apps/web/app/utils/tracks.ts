import type { AudioTrack, SubtitleTrack, TitlePrefs, Version } from '~/api/types'

/** Дорожка на другой версии или в другой серии, похожая на выбранную: сама, та же студия и язык, язык, по умолчанию */
/** Та же озвучка в другой версии или серии; ничего похожего — пусто */
export function sameAudio(tracks: AudioTrack[], want: Pick<AudioTrack, 'id' | 'lang' | 'studio' | 'dubType'> & { title?: string | null }): AudioTrack | undefined {
  return tracks.find(t => t.id === want.id)
    ?? tracks.find(t => t.lang === want.lang && !!want.studio && t.studio === want.studio)
    ?? tracks.find(t => t.lang === want.lang && !!want.title && t.title === want.title)
    ?? tracks.find(t => t.lang === want.lang && t.dubType === want.dubType)
    ?? tracks.find(t => t.lang === want.lang)
}

export function matchAudio(tracks: AudioTrack[], want?: AudioTrack | null): AudioTrack | undefined {
  return (want && sameAudio(tracks, want)) ?? tracks.find(t => t.default) ?? tracks[0]
}

export function matchSubtitle(tracks: SubtitleTrack[], want?: SubtitleTrack | null): SubtitleTrack | undefined {
  if (!want) return undefined
  return tracks.find(t => t.id === want.id)
    ?? tracks.find(t => t.lang === want.lang && t.forced === want.forced && t.format === want.format)
    ?? tracks.find(t => t.lang === want.lang && t.forced === want.forced)
}

export const findAudio = (v: Version | undefined, id?: string | null) => v?.audio.find(a => a.id === id)
export const findSubtitle = (v: Version | undefined, id?: string | null) => v?.subtitles.find(s => s.id === id)

/** Что запомнить для тайтла, когда человек сам выбрал дорожку */
export const audioPrefs = (a: AudioTrack, all: AudioTrack[]): TitlePrefs => ({ audioLang: a.lang, audioStudioId: a.studioId ?? null, dubType: a.dubType, audioName: a.title ?? null, audioIndex: all.findIndex(x => x.id === a.id) })
export const versionPrefs = (v: Version): TitlePrefs => ({ versionHeight: v.height, release: v.release ?? null })
export const subtitlePrefs = (s?: SubtitleTrack | null): TitlePrefs => (s ? { subtitleLang: s.lang, subtitleMode: s.forced ? 'forced' : 'always' } : { subtitleMode: 'off' })

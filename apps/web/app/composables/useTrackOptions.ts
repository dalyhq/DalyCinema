import type { AudioTrack, SubtitleTrack, Version } from '~/api/types'

export const OFF = 'off'
/** Строки выбора дорожек — одинаковые на странице тайтла и в плеере */
export function useTrackOptions() {
  const fmt = useFmt()
  const { t } = useI18n()
  return {
    audio: (list: AudioTrack[]) => list.map(a => ({ id: a.id, name: fmt.audioName(a), meta: fmt.audioMeta(a) })),
    subs: (list: SubtitleTrack[]) => [{ id: OFF, name: t('tracks.offFull') }, ...list.map(s => ({ id: s.id, name: fmt.subName(s), meta: fmt.subMeta(s) }))],
    versions: (list: Version[]) => list.map(v => ({ id: v.id, name: v.label, meta: [codecName(v.codec), v.hdr ? ({ hdr10: 'HDR10', hlg: 'HLG', dv: 'Dolby Vision' })[v.hdr] : '', fmt.size(v.sizeBytes), v.streaming ? t('tracks.streaming') : ''].filter(Boolean) })),
  }
}

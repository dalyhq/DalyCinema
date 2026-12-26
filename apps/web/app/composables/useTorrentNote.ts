import type { TorrentStatus, Version } from '~/api/types'
import { api } from '~/api/client'
import type { Player } from './usePlayer'

const POLL_MS = 2000
/** Столько ждём, прежде чем объяснить: из буфера кадр появляется быстрее */
const SOON_MS = 700

/** Подпись к ожиданию видео из раздачи: «Ждём раздачу · 1,0 МБ/с · 1 участник». Пустая — ждём недолго или файл свой */
export function useTorrentNote(p: Player, titleId: () => string, episodeId: () => string | undefined) {
  const { t } = useI18n()
  const fmt = useFmt()
  const streaming = ref(false)
  const status = shallowRef<TorrentStatus | null>(null)
  const shown = ref(false)
  let run = 0
  const busy = computed(() => (p.opening.value || p.waiting.value) && !p.error.value)

  /** Сессии ещё нет, а ответ о файле уже можно спросить */
  const fromTorrent = async () => p.session.value?.streaming
    ?? (await api.get<{ versions: Version[] }>(`/titles/${titleId()}/versions`, { episode: episodeId() })).versions.some(v => v.streaming)

  async function look(own: number) {
    try {
      const s = p.session.value
      if (!streaming.value) streaming.value = await fromTorrent()
      if (streaming.value) {
        const x = await (s ? api.get<TorrentStatus>(`/playback/${s.id}/torrent`) : api.get<TorrentStatus>(`/titles/${titleId()}/torrent`, { episode: episodeId() }))
        if (own === run) status.value = x
      }
    }
    catch { /* подпись необязательна: ошибку воспроизведения покажет сам плеер */ }
    if (own !== run) return
    shown.value = streaming.value && !status.value?.complete
    setTimeout(() => { if (own === run) look(own) }, POLL_MS)
  }
  // Короткую подгрузку не подписываем: строка только мелькнула бы
  watch(busy, (b) => {
    const own = ++run
    if (b) setTimeout(() => { if (own === run) look(own) }, p.session.value ? SOON_MS : POLL_MS)
    else shown.value = false
  }, { immediate: true })
  watch(() => p.session.value?.id, () => { status.value = null; streaming.value = !!p.session.value?.streaming })
  onScopeDispose(() => { run++ })

  return computed(() => {
    if (!shown.value) return null
    const s = status.value
    if (!s?.peers) return t('player.torrent.seek')
    return [t('player.torrent.wait'), s.downBps && fmt.speed(s.downBps), t('n.peers', s.peers)].filter(Boolean).join(' · ')
  })
}

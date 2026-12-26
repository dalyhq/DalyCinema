import type { FlowHealth } from '~/api/types'

type Frames = HTMLVideoElement & { requestVideoFrameCallback?: (f: (now: number, m: { presentedFrames: number }) => void) => number }
const HZ_MS = 1000

/** Как видео идёт на самом деле: раскодировано, выведено, ждали, перематывали. Копит с прошлого `take` */
export function useHealth(video: Readonly<Ref<HTMLVideoElement | null>>, now: () => Pick<FlowHealth, 'aheadMs' | 'netBps' | 'driftMs'>) {
  let from = performance.now()
  let sum = { played: 0, stalls: 0, stall: 0, seeks: 0, freeze: 0 }
  let playAt: number | null = null
  let stallAt: number | null = null
  let begun = false
  let hidden = document.hidden
  let hz: number | null = null
  let failed: string | null = null
  let shown: number | null = null
  let was: { frames: number | null, dropped: number | null, shown: number | null } = { frames: null, dropped: null, shown: null }

  // ─── Кадры, дошедшие до экрана ───
  let watched: Frames | null = null
  watch(video, (v) => {
    if (!v || v === watched) return
    watched = v
    shown = null
    const each = (_: number, m: { presentedFrames: number }) => { if (watched !== v) return; shown = m.presentedFrames; watched?.requestVideoFrameCallback?.(each) }
    watched.requestVideoFrameCallback?.(each)
  }, { immediate: true })
  const counted = () => { const q = video.value?.getVideoPlaybackQuality?.(); return { frames: q?.totalVideoFrames ?? null, dropped: q?.droppedVideoFrames ?? null, shown } }
  /** Новое видео начинает счёт заново */
  const since = (a: number | null, b: number | null) => (a == null ? null : b == null || a < b ? a : a - b)

  // ─── Ход, ожидания, перемотки ───
  const pausePlay = () => { if (playAt != null) { sum.played += performance.now() - playAt; playAt = null } }
  const endStall = () => { if (stallAt != null) { sum.stall += performance.now() - stallAt; stallAt = null } }
  useEventListener(video, 'playing', () => { begun = true; endStall(); playAt ??= performance.now() })
  useEventListener(video, ['pause', 'ended', 'emptied'], () => { pausePlay(); endStall() })
  useEventListener(video, 'emptied', () => { begun = false })
  useEventListener(video, 'waiting', () => {
    pausePlay()
    if (begun && !video.value!.seeking && stallAt == null) { sum.stalls++; stallAt = performance.now() }
  })
  useEventListener(video, 'seeking', () => { if (begun) sum.seeks++ })
  useEventListener(document, 'visibilitychange', () => { if (document.hidden) hidden = true; beat = performance.now() })

  // ─── Страница и экран ───
  let beat = performance.now()
  useIntervalFn(() => {
    const t = performance.now()
    // Свёрнутую вкладку браузер будит редко — это не зависание
    if (!document.hidden) sum.freeze = Math.max(sum.freeze, t - beat - 250)
    beat = t
  }, 250)
  /** Частоту экрана меряем секунду из десяти: непрерывный счёт сам грузил бы слабый компьютер */
  function measure() {
    if (document.hidden || playAt == null) return
    let n = 0
    const start = performance.now()
    const tick = (t: number) => { n++; if (t - start < HZ_MS) requestAnimationFrame(tick); else hz = n * 1000 / (t - start) }
    requestAnimationFrame(tick)
  }
  useIntervalFn(measure, 10_000)

  function take(): FlowHealth {
    const t = performance.now()
    if (playAt != null) { sum.played += t - playAt; playAt = t }
    if (stallAt != null) { sum.stall += t - stallAt; stallAt = t }
    const c = counted()
    const v = video.value
    const out: FlowHealth = {
      ...now(), ms: t - from, playedMs: sum.played, frames: since(c.frames, was.frames), dropped: since(c.dropped, was.dropped), shown: since(c.shown, was.shown),
      screenHz: hz, freezeMs: Math.max(0, sum.freeze), stalls: sum.stalls, stallMs: sum.stall, seeks: sum.seeks, rate: v?.playbackRate ?? null,
      hidden: hidden && !document.pictureInPictureElement, error: failed,
    }
    was = c
    from = t
    sum = { played: 0, stalls: 0, stall: 0, seeks: 0, freeze: 0 }
    hidden = document.hidden
    failed = null
    return out
  }
  return { take, shown: () => shown, fail: (e: string) => { failed = e } }
}

/** Что за устройство: по этому видно, раскодирует ли видео видеокарта */
export async function aboutDevice(engine: string, v: { codec?: string, width: number, height: number, bitrate?: number | null, fps?: number | null }): Promise<Record<string, string | number | boolean>> {
  const out: Record<string, string | number | boolean> = { ua: navigator.userAgent, engine, screen: `${screen.width}×${screen.height} @${devicePixelRatio}`, cores: navigator.hardwareConcurrency }
  const extra = navigator as Navigator & { deviceMemory?: number, connection?: { effectiveType?: string, downlink?: number } }
  if (extra.deviceMemory) out.memoryGb = extra.deviceMemory
  if (extra.connection?.effectiveType) out.net = `${extra.connection.effectiveType} ${extra.connection.downlink ?? ''}`.trim()
  try {
    const gl = document.createElement('canvas').getContext('webgl')
    const info = gl?.getExtension('WEBGL_debug_renderer_info')
    if (gl) out.gpu = String(gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER))
    else out.gpu = 'none'
    gl?.getExtension('WEBGL_lose_context')?.loseContext()
  }
  catch { /* закрыто настройками */ }
  const type = ({ h264: 'video/mp4; codecs="avc1.640028"', hevc: 'video/mp4; codecs="hvc1.1.6.L120.90"', av1: 'video/mp4; codecs="av01.0.08M.08"' } as Record<string, string>)[v.codec ?? '']
  if (type && v.width && navigator.mediaCapabilities) {
    try {
      const can = await navigator.mediaCapabilities.decodingInfo({ type: 'media-source', video: { contentType: type, width: v.width, height: v.height, bitrate: v.bitrate || 8_000_000, framerate: v.fps || 24 } })
      out.smooth = can.smooth
      out.hardware = can.powerEfficient
    }
    catch { /* браузер не ответил */ }
  }
  return out
}

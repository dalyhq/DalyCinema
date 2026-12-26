import type { ClientCaps } from '~/api/types'

const VIDEO: Record<string, string[]> = {
  h264: ['video/mp4; codecs="avc1.640028"'],
  hevc: ['video/mp4; codecs="hvc1.2.4.L150.B0"', 'video/mp4; codecs="hvc1.1.6.L120.90"'],
  av1: ['video/mp4; codecs="av01.0.08M.10"', 'video/mp4; codecs="av01.0.08M.08"'],
  vp9: ['video/mp4; codecs="vp09.00.40.08"', 'video/webm; codecs="vp9"'],
}
const AUDIO: Record<string, string> = {
  aac: 'audio/mp4; codecs="mp4a.40.2"', ac3: 'audio/mp4; codecs="ac-3"', eac3: 'audio/mp4; codecs="ec-3"',
  mp3: 'audio/mpeg', opus: 'audio/mp4; codecs="opus"', flac: 'audio/mp4; codecs="flac"', alac: 'audio/mp4; codecs="alac"',
}

/** Safari играет HLS сам — с AirPlay и системным звуком; остальным нужен hls.js */
export function nativeHls(): boolean {
  const ua = navigator.userAgent
  const safari = /^((?!chrome|chromium|android|crios|fxios|edg).)*safari/i.test(ua) || /iP(hone|ad|od)/.test(ua)
  return safari && !!document.createElement('video').canPlayType('application/vnd.apple.mpegurl')
}

export function detectCaps(): ClientCaps {
  const probe = document.createElement('video')
  const mse = typeof MediaSource !== 'undefined' ? MediaSource : (window as unknown as { ManagedMediaSource?: typeof MediaSource }).ManagedMediaSource
  const native = nativeHls()
  const can = (type: string) => (native || !mse ? !!probe.canPlayType(type) : mse.isTypeSupported(type))
  return {
    platform: 'web',
    video: Object.keys(VIDEO).filter(k => VIDEO[k]!.some(can)),
    audio: Object.keys(AUDIO).filter(k => can(AUDIO[k]!)),
    containers: ['mp4', ...(probe.canPlayType('video/webm; codecs="vp9"') ? ['webm'] : [])],
    hdr: matchMedia('(dynamic-range: high)').matches,
    maxHeight: null,
    maxChannels: null,
    ass: typeof WebAssembly !== 'undefined' && typeof OffscreenCanvas !== 'undefined',
  }
}

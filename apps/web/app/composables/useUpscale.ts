import type { UpscaleSettings } from '~/api/types'
import type { Player } from './usePlayer'
import type { Upscaler } from '~/utils/upscaleGpu'

type Seen = { mediaTime: number }
type Frames = HTMLVideoElement & { requestVideoFrameCallback?: (f: (now: number, m: Seen) => void) => number, cancelVideoFrameCallback?: (id: number) => void }
/** Почему улучшать нечего или нечем */
export type UpscaleWhy = 'small' | 'hdr' | 'gpu' | 'weak' | null
/** Кадров в пути на видеокарте: третий уже отстал бы от звука */
const AHEAD = 2
/** Сколько мс средняя сеть считает кадр такого размера */
const known = new Map<string, number>()

/** Улучшение картинки на этом устройстве: кадр видео → сеть → холст поверх видео. Правила — docs/upscale.md */
export function useUpscale(p: Player, video: Readonly<Ref<HTMLVideoElement | null>>, canvas: Readonly<Ref<HTMLCanvasElement | null>>, cover: Readonly<Ref<boolean>>) {
  const { t } = useI18n()
  const ui = useUi()
  const { save, part } = useSettings()
  const mode = part('upscale', 'mode')
  const clean = part('upscale', 'clean')
  const s = p.session
  /** У остального такой строки в настройках нет */
  const fits = computed(() => !!s.value && !s.value.extra && canUpscale(s.value.title))
  const able = ref<boolean | null>(null)
  const size = ref({ w: 0, h: 0 })
  const box = reactive({ w: 0, h: 0 })
  useResizeObserver(() => video.value?.parentElement, ([e]) => { box.w = e!.contentRect.width; box.h = e!.contentRect.height })
  const { pixelRatio } = useDevicePixelRatio()
  const target = computed(() => (size.value.w && box.w ? canvasSize(size.value, box, pixelRatio.value, cover.value) : null))
  /** Чего это устройство не тянет, помнит только оно и только про такой размер кадра: завтра видеокарта может быть свободнее */
  const limits = useLocalStorage<Record<string, { net: Net | 'none', at: number }>>('dc_upscale_limit', {})
  const key = computed(() => `${size.value.w}×${size.value.h}`)
  const limit = computed(() => { const l = limits.value[key.value]; return l && Date.now() - l.at < 3 * 86_400_000 ? l.net : null })
  const why = computed<UpscaleWhy>(() => (able.value === false ? 'gpu' : s.value?.version.hdr && s.value.decision.video !== 'transcode' ? 'hdr' : target.value && target.value.scale < WORTH ? 'small' : limit.value === 'none' ? 'weak' : null))

  /** Что работает сейчас: статистике и подписи у «Авто» */
  const now = shallowRef<{ net: Net, clean: boolean, w: number, h: number, outW: number, outH: number, ms: number } | null>(null)
  /** Первый кадр нарисован: холст можно показывать */
  const shown = ref(false)
  const wants = computed(() => fits.value && mode.value !== 'off' && !why.value && size.value.w > 0)

  let run = 0
  let up: Upscaler | null = null
  let ctx: GPUCanvasContext | null = null
  let flying = 0
  let wait = 0
  /** Кадров подряд не вышло: один — перемотка или смена качества, много — видеокарта больше не отвечает */
  let failed = 0
  /** За последние три секунды: сколько кадров пришло и сколько пропустили */
  let tally = { from: 0, all: 0, late: 0 }

  function stop() {
    run++
    const v = video.value as Frames | null
    if (wait) v?.cancelVideoFrameCallback?.(wait)
    wait = 0
    up?.destroy()
    up = null
    now.value = null
    shown.value = false
    flying = failed = 0
  }

  async function draw() {
    const [v, c, u, to] = [video.value, canvas.value, up, target.value]
    if (!v || !c || !u || !ctx || !to || v.readyState < 2) return
    if (c.width !== to.w || c.height !== to.h) { c.width = to.w; c.height = to.h }
    const mine = run
    flying++
    try {
      const ms = await u.draw(v, ctx.getCurrentTexture())
      if (mine !== run) return
      shown.value = true
      failed = 0
      const was = now.value?.ms ?? 0
      now.value = { net: u.net, clean: u.clean, w: u.w, h: u.h, outW: to.w, outH: to.h, ms: was ? was * 0.9 + ms * 0.1 : ms }
    }
    catch { if (mine === run && ++failed > 5) stop() }
    finally { if (mine === run) flying-- }
  }

  const heavy = (net: Net) => slower(lighter(net))
  function slower(next: Net | null) {
    limits.value = { ...limits.value, [key.value]: { net: next ?? 'none', at: Date.now() } }
    ui.toast(next ? t('player.up.slower', { name: t(`player.up.modes.${next}`) }) : t('player.up.gaveUp'), { long: true })
  }

  /** Каждый показанный кадр. Видеокарта занята — кадр пропускаем: звук ждать не будет */
  function each() {
    const v = video.value as Frames | null
    const mine = run
    const next = () => {
      if (mine !== run || !v) return
      const at = performance.now()
      if (at - tally.from > 3000) {
        const slow = tally.all > 30 && tally.late / tally.all > 0.25
        const net = up?.net
        tally = { from: at, all: 0, late: 0 }
        if (slow && net) { heavy(net); return }
      }
      tally.all++
      if (flying >= AHEAD) tally.late++
      else draw()
      wait = v.requestVideoFrameCallback!(next)
    }
    if (v?.requestVideoFrameCallback) wait = v.requestVideoFrameCallback(next)
  }

  /** Размер известен раньше первого кадра, а мерить и рисовать можно только кадр */
  async function framed() {
    const v = video.value
    while (v && v === video.value && v.readyState < 2) await new Promise<void>(done => { for (const e of ['loadeddata', 'emptied']) v.addEventListener(e, () => done(), { once: true }) })
  }

  /** Меряем среднюю сеть на первом же кадре и помним итог, пока открыт сайт: завтра видеокарта может быть свободнее */
  async function measure(device: GPUDevice, w: number, h: number, format: string): Promise<number> {
    const kept = known.get(`${w}×${h}`)
    if (kept) return kept
    const { Upscaler } = await import('~/utils/upscaleGpu')
    const u = await Upscaler.make(device, 'fine', false, w, h, format)
    const to = device.createTexture({ size: [w * 2, h * 2, 1], format, usage: 16 })
    const ms: number[] = []
    try { for (let i = 0; i < 6; i++) ms.push(await u.draw(video.value!, to)) }
    finally { u.destroy(); to.destroy() }
    const mid = ms.sort((a, b) => a - b)[2]!
    known.set(`${w}×${h}`, mid)
    return mid
  }
  /** Неподъёмную сеть не включаем даже по просьбе: секунды рывков хуже обычной картинки */
  async function choose(device: GPUDevice, w: number, h: number, format: string): Promise<Net> {
    const wish = mode.value
    const ms = await measure(device, w, h, format)
    let top: Net = wish as Net
    if (wish === 'auto') {
      const battery = await (navigator as Navigator & { getBattery?: () => Promise<{ charging: boolean }> }).getBattery?.().catch(() => null)
      top = matchMedia('(pointer: coarse)').matches || battery?.charging === false ? 'fine' : 'max'
    }
    return fitNet(ms, 1000 / (s.value?.version.video?.fps || 24) / (video.value?.playbackRate || 1), top)
  }

  async function start() {
    stop()
    if (!wants.value) return
    const mine = run
    const { w, h } = size.value
    try {
      const { Upscaler, gpu } = await import('~/utils/upscaleGpu')
      const device = await gpu()
      if (mine !== run) return
      able.value = !!device
      if (!device || !canvas.value) return
      device.lost.then(() => { if (up?.device === device) stop() })
      const format = navigator.gpu!.getPreferredCanvasFormat()
      await framed()
      if (mine !== run) return
      let net = await choose(device, w, h, format)
      if (mine !== run) return
      // Просили сильнее: говорим один раз, `limit` это запомнит и начнёт заново с посильной
      if (mode.value !== 'auto' && NETS.indexOf(net) < NETS.indexOf(limit.value && limit.value !== 'none' ? limit.value : mode.value as Net)) { slower(net); return }
      if (limit.value && limit.value !== 'none' && NETS.indexOf(limit.value) < NETS.indexOf(net)) net = limit.value
      const made = await Upscaler.make(device, net, clean.value, w, h, format)
      if (mine !== run) { made.destroy(); return }
      ctx = canvas.value.getContext('webgpu') as GPUCanvasContext | null
      if (!ctx) { made.destroy(); able.value = false; return }
      ctx.configure({ device, format, alphaMode: 'opaque' })
      up = made
      tally = { from: performance.now() + 1000, all: 0, late: 0 }
      await draw()
      if (mine === run) each()
    }
    catch { if (mine === run) { stop(); able.value = false } }
  }

  /** Выбрали на этом устройстве рукой — пробуем заново, даже если раньше не тянуло */
  function set(o: Partial<UpscaleSettings>) { limits.value = {}; save({ upscale: o }) }

  const measureVideo = () => { const v = video.value; if (v && (v.videoWidth !== size.value.w || v.videoHeight !== size.value.h)) size.value = { w: v.videoWidth, h: v.videoHeight } }
  useEventListener(video, ['loadedmetadata', 'resize', 'emptied'], measureVideo)
  onMounted(() => { able.value = 'gpu' in navigator && 'requestVideoFrameCallback' in HTMLVideoElement.prototype ? null : false })
  watch([wants, mode, clean, limit, size, canvas], start)
  // На паузе новых кадров нет: перерисовываем сами
  watch(target, () => { if (video.value?.paused) draw() })
  onBeforeUnmount(stop)

  return { fits, mode, clean, why, now, shown, set }
}
export type Upscale = ReturnType<typeof useUpscale>

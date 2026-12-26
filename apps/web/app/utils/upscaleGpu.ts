import type { Net, NetFile } from './upscale'
import { composeWgsl, half, intakeWgsl, layerWgsl, matrices, netFile, parseNet, places } from './upscale'

const USE = { copySrc: 1, copyDst: 2, sampled: 4, storage: 8, target: 16 }
const BUF = { copyDst: 8, uniform: 64 }

/** Устройство одно на страницу: заводится долго, а плееров подряд бывает много */
let shared: Promise<GPUDevice | null> | null = null
export function gpu(): Promise<GPUDevice | null> {
  shared ??= (async () => {
    const adapter = await navigator.gpu?.requestAdapter({ powerPreference: 'high-performance' })
    if (!adapter) return null
    const device = await adapter.requestDevice({ requiredFeatures: adapter.features.has('shader-f16') ? ['shader-f16'] : [] })
    device.lost.then(() => { shared = null })
    return device
  })().catch(() => null)
  return shared
}

const files = new Map<string, Promise<NetFile>>()
const file = (name: string) => {
  let f = files.get(name)
  if (!f) {
    f = fetch(`/upscale/${name}.nn`).then(async (r) => { if (!r.ok) throw new Error(`сеть ${name}: ${r.status}`); return parseNet(await r.arrayBuffer()) })
    f.catch(() => files.delete(name))
    files.set(name, f)
  }
  return f
}

/** Одна сеть под один размер кадра. draw() рисует текущий кадр видео в холст и говорит, когда видеокарта закончила */
export class Upscaler {
  private readonly bins: { destroy: () => void }[] = []
  private readonly steps: { pipe: GPUPipeline, group: object }[] = []
  private compose!: { pipe: GPUPipeline, group: object, scale: GPUBuffer }
  private frame!: GPUTexture
  private intake!: GPUPipeline
  private outer: GPUPipeline | null = null
  private gone = false

  private constructor(readonly device: GPUDevice, readonly net: Net, readonly clean: boolean, readonly w: number, readonly h: number, readonly format: string) {}

  static async make(device: GPUDevice, net: Net, clean: boolean, w: number, h: number, format: string): Promise<Upscaler> {
    const u = new Upscaler(device, net, clean, w, h, format)
    try { await u.build(await file(netFile(net, clean))) }
    catch (e) { u.destroy(); throw e }
    return u
  }

  private texture(usage: number, layers = 1) {
    const t = this.device.createTexture({ size: [this.w, this.h, layers], format: 'rgba16float', usage })
    this.bins.push(t)
    return t
  }
  private uniform(data: ArrayBufferView) {
    const b = this.device.createBuffer({ size: Math.ceil(data.byteLength / 16) * 16, usage: BUF.uniform | BUF.copyDst })
    this.device.queue.writeBuffer(b, 0, data)
    this.bins.push(b)
    return b
  }
  private compute(code: string) { return this.device.createComputePipelineAsync({ layout: 'auto', compute: { module: this.device.createShaderModule({ code }), entryPoint: 'main' } }) }

  private async build(net: NetFile) {
    const f16 = this.device.features.has('shader-f16')
    const module = this.device.createShaderModule({ code: composeWgsl(net) })
    const [intake, outer, compose, ...layers] = await Promise.all([
      this.compute(intakeWgsl(false)),
      this.device.importExternalTexture ? this.compute(intakeWgsl(true)).catch(() => null) : null,
      this.device.createRenderPipelineAsync({ layout: 'auto', vertex: { module, entryPoint: 'vs' }, fragment: { module, entryPoint: 'fs', targets: [{ format: this.format }] }, primitive: { topology: 'triangle-list' } }),
      ...net.layers.map((_, i) => this.compute(layerWgsl(net, i, f16))),
    ])
    this.intake = intake
    this.outer = outer
    this.frame = this.texture(USE.sampled | USE.storage)
    const at = places(net)
    const held = new Map<number, GPUTextureView>()
    net.layers.forEach((l, i) => { if (!held.has(at[i]!)) held.set(at[i]!, this.texture(USE.sampled | USE.storage, l.out / 4).createView({ dimension: '2d-array' })) })
    const of = (i: number) => (i < 0 ? this.frame.createView() : held.get(at[i]!)!)
    net.layers.forEach((l, i) => {
      const n = matrices(net, l) * 16
      const raw = net.weights.subarray(l.at, l.at + n)
      const w = this.uniform(f16 ? raw : Float32Array.from(raw, half))
      const b = this.uniform(Float32Array.from(net.weights.subarray(l.at + n, l.at + n + l.out), half))
      const views = [...l.in, ...(l.add == null ? [] : [l.add])].map(of)
      const pipe = layers[i]!
      const group = this.device.createBindGroup({ layout: pipe.getBindGroupLayout(0), entries: [{ binding: 0, resource: { buffer: w } }, { binding: 1, resource: { buffer: b } }, { binding: 2, resource: of(i) }, ...views.map((v, j) => ({ binding: 3 + j, resource: v }))] })
      this.steps.push({ pipe, group })
    })
    const scale = this.uniform(new Float32Array(4))
    const sampler = this.device.createSampler({ magFilter: 'linear', minFilter: 'linear' })
    this.compose = { pipe: compose, scale, group: this.device.createBindGroup({ layout: compose.getBindGroupLayout(0), entries: [{ binding: 0, resource: this.frame.createView() }, { binding: 1, resource: of(net.layers.length - 1) }, { binding: 2, resource: sampler }, { binding: 3, resource: { buffer: scale } }] }) }
  }

  /** Кадр видео — на видеокарту. Firefox напрямую не умеет: копируем */
  private take(e: GPUEncoder, source: HTMLVideoElement | GPUTexture) {
    let pipe = this.intake
    let from: object
    if (!('createView' in source)) {
      try { if (this.outer) { from = this.device.importExternalTexture!({ source }); pipe = this.outer } }
      catch { this.outer = null }
      if (!from!) {
        this.copy ??= this.device.createTexture({ size: [this.w, this.h, 1], format: 'rgba8unorm', usage: USE.sampled | USE.copyDst | USE.target })
        this.device.queue.copyExternalImageToTexture({ source }, { texture: this.copy }, [this.w, this.h])
        from = this.copy.createView()
      }
    }
    else from = source.createView()
    const pass = e.beginComputePass()
    pass.setPipeline(pipe)
    pass.setBindGroup(0, this.device.createBindGroup({ layout: pipe.getBindGroupLayout(0), entries: [{ binding: 0, resource: from! }, { binding: 1, resource: this.frame.createView() }] }))
    pass.dispatchWorkgroups(Math.ceil(this.w / 8), Math.ceil(this.h / 8))
    pass.end()
  }
  private copy: GPUTexture | null = null

  /** Отдаёт время от отправки до готовности, мс */
  async draw(source: HTMLVideoElement | GPUTexture, target: GPUTexture): Promise<number> {
    if (this.gone) return 0
    const from = performance.now()
    this.device.queue.writeBuffer(this.compose.scale, 0, new Float32Array([target.width / this.w, target.height / this.h, 0, 0]))
    const e = this.device.createCommandEncoder()
    this.take(e, source)
    const pass = e.beginComputePass()
    for (const s of this.steps) { pass.setPipeline(s.pipe); pass.setBindGroup(0, s.group); pass.dispatchWorkgroups(Math.ceil(this.w / 8), Math.ceil(this.h / 8)) }
    pass.end()
    const show = e.beginRenderPass({ colorAttachments: [{ view: target.createView(), loadOp: 'clear', storeOp: 'store' }] })
    show.setPipeline(this.compose.pipe)
    show.setBindGroup(0, this.compose.group)
    show.draw(3)
    show.end()
    this.device.queue.submit([e.finish()])
    await this.device.queue.onSubmittedWorkDone()
    return performance.now() - from
  }

  destroy() {
    this.gone = true
    this.bins.forEach(b => b.destroy())
    this.copy?.destroy()
  }
}

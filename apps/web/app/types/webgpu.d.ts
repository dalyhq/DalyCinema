/** Из WebGPU — только то, чем пользуется улучшение картинки: TypeScript этих типов ещё не знает */
interface GPUTextureView { readonly label?: string }
interface GPUTexture { createView: (o?: { dimension?: string }) => GPUTextureView, destroy: () => void, readonly width: number, readonly height: number }
interface GPUBuffer { destroy: () => void, mapAsync: (mode: number) => Promise<void>, getMappedRange: () => ArrayBuffer }
interface GPUPipeline { getBindGroupLayout: (n: number) => object }
interface GPUBound { binding: number, resource: object }
interface GPUPass { setPipeline: (p: GPUPipeline) => void, setBindGroup: (n: number, g: object) => void, dispatchWorkgroups: (x: number, y: number) => void, draw: (n: number) => void, end: () => void }
interface GPUEncoder { beginComputePass: () => GPUPass, beginRenderPass: (o: object) => GPUPass, copyTextureToBuffer: (from: object, to: object, size: number[]) => void, finish: () => object }
interface GPUWorkQueue {
  submit: (c: object[]) => void
  writeBuffer: (b: GPUBuffer, at: number, data: ArrayBufferView | ArrayBuffer) => void
  writeTexture: (to: object, data: ArrayBufferView, layout: object, size: number[]) => void
  copyExternalImageToTexture: (from: object, to: object, size: number[]) => void
  onSubmittedWorkDone: () => Promise<void>
}
interface GPUDevice {
  readonly features: ReadonlySet<string>
  readonly lost: Promise<{ reason: string, message: string }>
  readonly queue: GPUWorkQueue
  createTexture: (o: { size: number[], format: string, usage: number }) => GPUTexture
  createBuffer: (o: { size: number, usage: number }) => GPUBuffer
  createSampler: (o?: object) => object
  createShaderModule: (o: { code: string }) => object
  createComputePipelineAsync: (o: object) => Promise<GPUPipeline>
  createRenderPipelineAsync: (o: object) => Promise<GPUPipeline>
  createBindGroup: (o: { layout: object, entries: GPUBound[] }) => object
  createCommandEncoder: () => GPUEncoder
  importExternalTexture?: (o: { source: HTMLVideoElement }) => object
}
interface GPUAdapter { readonly features: ReadonlySet<string>, requestDevice: (o?: { requiredFeatures?: string[] }) => Promise<GPUDevice> }
interface GPUCanvasContext { configure: (o: { device: GPUDevice, format: string, alphaMode?: string }) => void, getCurrentTexture: () => GPUTexture }
interface Navigator { readonly gpu?: { requestAdapter: (o?: { powerPreference?: string }) => Promise<GPUAdapter | null>, getPreferredCanvasFormat: () => string } }

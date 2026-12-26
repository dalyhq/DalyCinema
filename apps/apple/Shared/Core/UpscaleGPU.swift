import CoreVideo
import Metal

/// Сеть улучшения на видеокарте. Шейдеры собираются под каждую сеть: код свёрток развёрнут, веса — в буферах.
///
/// Два пути. Общий — слои в `texture2d_array`: сперва читаем все точки, потом умножаем на матрицы 4×4. Быстрый — для цепочек 3×3 на
/// видеокартах с умножением матриц 8×8 (A14, M1 и новее): слои в буферах с рамкой в одну точку, группа из 32 потоков считает
/// 16 точек строки сразу. На M4 Pro он вдвое быстрее общего; Виноград — втрое медленнее, на него не хватает регистров.
///
/// После сборки живёт на одном потоке.
final class UpscaleGPU: @unchecked Sendable {
    enum Failure: Error { case device, memory, frame }
    static let device = MTLCreateSystemDefaultDevice()

    let device: any MTLDevice
    let file: UpscaleFile
    /// Считаем матрицами 8×8
    let fast: Bool
    private(set) var width = 0
    private(set) var height = 0

    private let passes: [Pass]
    private let edgeX: (any MTLComputePipelineState)?
    private let edgeY: (any MTLComputePipelineState)?
    private let intakeYUV: any MTLComputePipelineState
    private let intakeRGB: any MTLComputePipelineState
    private let final: any MTLRenderPipelineState
    private let cache: CVMetalTextureCache

    private var frame: (any MTLTexture)?
    private var result: (any MTLTexture)?
    private var textures: [any MTLTexture] = []
    private var buffers: [any MTLBuffer] = []

    private struct Pass {
        var state: any MTLComputePipelineState
        var weights: any MTLBuffer
        var bias: any MTLBuffer
        /// Считает группами по 16 точек, а не по точке
        var wide: Bool
    }

    /// Собирает шейдеры: от сотых секунды до нескольких секунд, поэтому не в главном потоке.
    /// `format` — точки поверхности, на которую рисуем; `plain` — только общий путь.
    init(_ file: UpscaleFile, device: (any MTLDevice)? = UpscaleGPU.device, format: MTLPixelFormat = .bgr10a2Unorm, plain: Bool = false) throws {
        guard let device else { throw Failure.device }
        self.device = device
        self.file = file
        let fast = !plain && file.chain && device.supportsFamily(.apple7)
        let options = MTLCompileOptions()
        options.mathMode = .fast
        let code = UpscaleCode(file: file, fast: fast)
        let library = try device.makeLibrary(source: code.text, options: options)
        func state(_ name: String) throws -> any MTLComputePipelineState {
            guard let f = library.makeFunction(name: name) else { throw Failure.device }
            return try device.makeComputePipelineState(function: f)
        }
        func buffer(_ w: [UInt16]) throws -> any MTLBuffer {
            guard let b = device.makeBuffer(bytes: w, length: w.count * 2) else { throw Failure.memory }
            return b
        }
        self.fast = fast
        passes = try file.layers.indices.map { i in
            let l = file.layers[i], n = file.matrices(l) * 16, wide = code.wide(i)
            let own = Array(file.weights[l.at..<l.at + n])
            let pass = try Pass(state: state("layer\(i)"), weights: buffer(wide ? Self.eights(own, out: l.out) : own),
                                bias: buffer(Array(file.weights[l.at + n..<l.at + n + l.out])), wide: wide)
            // Группа и есть одна матрица: на другой ширине расчёт неверен
            if wide, pass.state.threadExecutionWidth != 32 { throw Failure.device }
            return pass
        }
        edgeX = fast ? try state("edgeX") : nil
        edgeY = fast ? try state("edgeY") : nil
        intakeYUV = try state("intakeYUV")
        intakeRGB = try state("intakeRGB")
        let d = MTLRenderPipelineDescriptor()
        d.vertexFunction = library.makeFunction(name: "corner")
        d.fragmentFunction = library.makeFunction(name: "picture")
        d.colorAttachments[0].pixelFormat = format
        final = try device.makeRenderPipelineState(descriptor: d)
        var c: CVMetalTextureCache?
        CVMetalTextureCacheCreate(nil, nil, device, nil, &c)
        guard let c else { throw Failure.memory }
        cache = c
    }

    /// Матрицы 4×4 файла → 8×8 строками (строка — входной канал): точка ядра → восьмёрка входов → восьмёрка выходов
    private static func eights(_ w: [UInt16], out: Int) -> [UInt16] {
        let q = out / 4, b = out / 8
        var r = [UInt16](repeating: 0, count: w.count)
        for o in 0..<q { for i in 0..<q { for t in 0..<9 {
            let from = ((o * q + i) * 9 + t) * 16, to = ((t * b + i / 2) * b + o / 2) * 64 + (i % 2) * 32 + (o % 2) * 4
            for c in 0..<4 { for k in 0..<4 { r[to + c * 8 + k] = w[from + c * 4 + k] } }
        } } }
        return r
    }

    /// Точек в строке буфера: группы заходят за край, и по точке рамки с обеих сторон
    private var line: Int { (width + 15) / 16 * 16 + 2 }

    private func prepare(_ w: Int, _ h: Int) throws {
        guard w != width || h != height || result == nil else { return }
        (width, height) = (w, h)
        (frame, result, textures, buffers) = (nil, nil, [], [])
        func texture(_ slices: Int, array: Bool) throws -> any MTLTexture {
            let d = MTLTextureDescriptor()
            d.textureType = array ? .type2DArray : .type2D
            d.pixelFormat = .rgba16Float
            (d.width, d.height, d.arrayLength) = (w, h, slices)
            d.usage = [.shaderRead, .shaderWrite]
            d.storageMode = .private
            guard let t = device.makeTexture(descriptor: d) else { throw Failure.memory }
            return t
        }
        let places = file.places, last = file.layers.count - 1
        for p in 0..<(places.max() ?? 0) + 1 where p != places[last] || places.firstIndex(of: p) != last {
            let out = file.layers[places.firstIndex(of: p)!].out
            if fast {
                guard let b = device.makeBuffer(length: line * (h + 2) * out * 2, options: .storageModePrivate) else { throw Failure.memory }
                buffers.append(b)
            } else { textures.append(try texture(out / 4, array: true)) }
        }
        frame = try texture(1, array: false)
        result = try texture(1, array: true)
    }

    // MARK: Кадр

    /// Кадр → точки сети. Рисует их `draw`, хоть несколько раз.
    func run(_ pixels: CVPixelBuffer, _ commands: any MTLCommandBuffer) throws {
        try prepare(CVPixelBufferGetWidth(pixels), CVPixelBufferGetHeight(pixels))
        guard let frame, let result, let e = commands.makeComputeCommandEncoder() else { throw Failure.memory }
        defer { e.endEncoding() }
        try intake(pixels, commands, e, frame)
        let places = file.places, last = file.layers.count - 1
        var size = SIMD4<Int32>(Int32(width), Int32(height), Int32(line), 0)
        for (i, l) in file.layers.enumerated() {
            let p = passes[i]
            e.setComputePipelineState(p.state)
            e.setBuffer(p.weights, offset: 0, index: 0)
            e.setBuffer(p.bias, offset: 0, index: 1)
            e.setBytes(&size, length: 16, index: 2)
            // Последний слой всегда в текстуре: его читает рисование
            if i == last { e.setTexture(result, index: 0) } else if fast { e.setBuffer(buffers[places[i]], offset: 0, index: 3) } else { e.setTexture(textures[places[i]], index: 0) }
            for (n, from) in (l.in + (l.add.map { [$0] } ?? [])).enumerated() {
                if from < 0 { e.setTexture(frame, index: 1 + n) } else if fast { e.setBuffer(buffers[places[from]], offset: 0, index: 4 + n) } else { e.setTexture(textures[places[from]], index: 1 + n) }
            }
            if p.wide {
                e.setThreadgroupMemoryLength(16 * l.out * 2, index: 0)
                e.dispatchThreadgroups(MTLSize(width: (width + 15) / 16, height: height, depth: 1), threadsPerThreadgroup: MTLSize(width: 32, height: 1, depth: 1))
            } else { spread(e, p.state, width, height) }
            if fast, i != last, let edgeX, let edgeY {
                var quads = Int32(l.out / 4)
                e.setBytes(&quads, length: 4, index: 0)
                e.setComputePipelineState(edgeX)
                spread(e, edgeX, l.out / 4, height)
                e.setComputePipelineState(edgeY)
                spread(e, edgeY, l.out / 4, width + 2)
            }
        }
    }
    private func spread(_ e: any MTLComputeCommandEncoder, _ s: any MTLComputePipelineState, _ w: Int, _ h: Int) {
        // Кратные группы, а не точные потоки: точные умеют не все видеокарты. Лишнее шейдер отбросит сам
        let x = s.threadExecutionWidth, y = Swift.max(1, Swift.min(8, s.maxTotalThreadsPerThreadgroup / x))
        e.dispatchThreadgroups(MTLSize(width: (w + x - 1) / x, height: (h + y - 1) / y, depth: 1), threadsPerThreadgroup: MTLSize(width: x, height: y, depth: 1))
    }

    private func intake(_ pixels: CVPixelBuffer, _ commands: any MTLCommandBuffer, _ e: any MTLComputeCommandEncoder, _ frame: any MTLTexture) throws {
        var held: [CVMetalTexture] = []
        func plane(_ i: Int, _ f: MTLPixelFormat) throws -> any MTLTexture {
            let flat = !CVPixelBufferIsPlanar(pixels)
            var t: CVMetalTexture?
            CVMetalTextureCacheCreateTextureFromImage(nil, cache, pixels, nil, f, flat ? width : CVPixelBufferGetWidthOfPlane(pixels, i), flat ? height : CVPixelBufferGetHeightOfPlane(pixels, i), i, &t)
            guard let t, let m = CVMetalTextureGetTexture(t) else { throw Failure.frame }
            held.append(t)
            return m
        }
        if CVPixelBufferGetPixelFormatType(pixels) == kCVPixelFormatType_32BGRA {
            e.setComputePipelineState(intakeRGB)
            e.setTexture(try plane(0, .bgra8Unorm), index: 1)
        } else {
            guard var c = UpscaleColor(pixels) else { throw Failure.frame }
            e.setComputePipelineState(intakeYUV)
            e.setTexture(try plane(0, c.deep ? .r16Unorm : .r8Unorm), index: 1)
            e.setTexture(try plane(1, c.deep ? .rg16Unorm : .rg8Unorm), index: 2)
            e.setBytes(&c.numbers, length: MemoryLayout<UpscaleColor.Numbers>.stride, index: 0)
        }
        e.setTexture(frame, index: 0)
        spread(e, intakeYUV, width, height)
        // Кадр плеера занят, пока его читает видеокарта
        let keep = Held(held, pixels)
        commands.addCompletedHandler { _ in keep.free() }
    }
    private final class Held: @unchecked Sendable {
        private var things: [Any]
        init(_ t: [CVMetalTexture], _ p: CVPixelBuffer) { things = t + [p] }
        func free() { things = [] }
    }

    /// Последний посчитанный кадр во всю поверхность.
    func draw(_ commands: any MTLCommandBuffer, to target: any MTLTexture) throws {
        let d = MTLRenderPassDescriptor()
        d.colorAttachments[0].texture = target
        d.colorAttachments[0].loadAction = .dontCare
        d.colorAttachments[0].storeAction = .store
        guard let frame, let result, let e = commands.makeRenderCommandEncoder(descriptor: d) else { throw Failure.memory }
        var scale = SIMD2(Float(target.width) / Float(width), Float(target.height) / Float(height))
        e.setRenderPipelineState(final)
        e.setFragmentTexture(frame, index: 0)
        e.setFragmentTexture(result, index: 1)
        e.setFragmentBytes(&scale, length: 8, index: 0)
        e.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        e.endEncoding()
    }
}

/// Как из яркости и цветности кадра получить RGB: по меткам самого видео.
struct UpscaleColor {
    struct Numbers { var y = SIMD4<Float>(), r = SIMD4<Float>(), g = SIMD4<Float>(), b = SIMD4<Float>() }
    var numbers = Numbers()
    /// Больше 8 бит на канал
    let deep: Bool

    init?(_ p: CVPixelBuffer) {
        let full: Bool
        switch CVPixelBufferGetPixelFormatType(p) {
        case kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange: (deep, full) = (false, false)
        case kCVPixelFormatType_420YpCbCr8BiPlanarFullRange: (deep, full) = (false, true)
        case kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange: (deep, full) = (true, false)
        case kCVPixelFormatType_420YpCbCr10BiPlanarFullRange: (deep, full) = (true, true)
        default: return nil
        }
        let label = { (k: CFString) in CVBufferCopyAttachment(p, k, nil) as? String }
        let kr: Float, kb: Float
        switch label(kCVImageBufferYCbCrMatrixKey) {
        // Европейская запись той же матрицы своего имени у системы не имеет
        case kCVImageBufferYCbCrMatrix_ITU_R_601_4 as String as String, "YCbCrMatrix#5": (kr, kb) = (0.299, 0.114)
        case kCVImageBufferYCbCrMatrix_SMPTE_240M_1995 as String as String: (kr, kb) = (0.212, 0.087)
        case kCVImageBufferYCbCrMatrix_ITU_R_2020 as String as String: (kr, kb) = (0.2627, 0.0593)
        default: (kr, kb) = (0.2126, 0.0722)
        }
        // Десять бит лежат в старших разрядах шестнадцати
        let unit: Float = deep ? 64.0 / 65535 : 1.0 / 255, k: Float = deep ? 4 : 1
        let low = full ? 0 : 16 * k * unit, y = 1 / (full ? (256 * k - 1) * unit : 219 * k * unit)
        let mid = 128 * k * unit, c = 1 / (full ? (256 * k - 1) * unit : 224 * k * unit), kg = 1 - kr - kb
        let centered = label(kCVImageBufferChromaLocationTopFieldKey) == kCVImageBufferChromaLocation_Center as String
        numbers.y = SIMD4(low, mid, centered ? 0 : 0.25, 0)
        numbers.r = SIMD4(y, 0, 2 * (1 - kr) * c, 0)
        numbers.g = SIMD4(y, -2 * (1 - kb) * kb / kg * c, -2 * (1 - kr) * kr / kg * c, 0)
        numbers.b = SIMD4(y, 2 * (1 - kb) * c, 0, 0)
    }
}

/// Текст шейдеров сети.
struct UpscaleCode {
    let file: UpscaleFile
    /// Слои в буферах и матрицы 8×8
    let fast: Bool

    func wide(_ i: Int) -> Bool { fast && i > 0 && i < file.layers.count - 1 }
    var text: String { ([Self.common, fast ? Self.edges : ""] + file.layers.indices.map { wide($0) ? eights($0) : fours($0) } + [picture]).joined(separator: "\n") }

    private static let common = """
    #include <metal_stdlib>
    using namespace metal;
    struct Color { float4 y, r, g, b; };
    constant half3 luma = half3(0.2126h, 0.7152h, 0.0722h);
    static void put(texture2d<half, access::write> to, uint2 p, float3 c) { half3 v = half3(saturate(c)); to.write(half4(v, dot(v, luma)), p); }
    kernel void intakeRGB(texture2d<half, access::write> to [[texture(0)]], texture2d<float, access::read> from [[texture(1)]], uint2 p [[thread_position_in_grid]]) {
      if (p.x < to.get_width() && p.y < to.get_height()) put(to, p, from.read(p).rgb);
    }
    kernel void intakeYUV(texture2d<half, access::write> to [[texture(0)]], texture2d<float, access::read> bright [[texture(1)]], texture2d<float> tint [[texture(2)]],
                          constant Color &k [[buffer(0)]], uint2 p [[thread_position_in_grid]]) {
      if (p.x >= to.get_width() || p.y >= to.get_height()) return;
      constexpr sampler s(filter::linear, address::clamp_to_edge);
      float2 at = (float2(p) + 0.5) / 2 + float2(k.y.z, 0);
      float3 v = float3(bright.read(p).r - k.y.x, tint.sample(s, at / float2(tint.get_width(), tint.get_height())).rg - k.y.y);
      put(to, p, float3(dot(k.r.xyz, v), dot(k.g.xyz, v), dot(k.b.xyz, v)));
    }
    """

    /// Рамка повторяет крайние точки: свёртке не нужно проверять, где край
    private static let edges = """
    kernel void edgeX(constant int &quads [[buffer(0)]], constant int4 &size [[buffer(2)]], device half4 *o [[buffer(3)]], uint2 p [[thread_position_in_grid]]) {
      if (int(p.x) >= quads || int(p.y) >= size.y) return;
      device half4 *line = o + (p.y + 1) * size.z * quads + p.x;
      line[0] = line[quads]; line[(size.x + 1) * quads] = line[size.x * quads];
    }
    kernel void edgeY(constant int &quads [[buffer(0)]], constant int4 &size [[buffer(2)]], device half4 *o [[buffer(3)]], uint2 p [[thread_position_in_grid]]) {
      if (int(p.x) >= quads || int(p.y) >= size.x + 2) return;
      device half4 *c = o + p.y * quads + p.x; int row = size.z * quads;
      c[0] = c[row]; c[(size.y + 1) * row] = c[size.y * row];
    }
    """

    /// Слой точка за точкой. Сперва все чтения, потом умножения: раздавать точку выходам по одной в 1,3 раза медленнее.
    private func fours(_ n: Int) -> String {
        let l = file.layers[n], outs = l.out / 4, all = file.quads(l), taps = l.k * l.k, last = n == file.layers.count - 1
        var args = ["constant half4x4 *w [[buffer(0)]]", "constant half4 *b [[buffer(1)]]", "constant int4 &size [[buffer(2)]]"]
        args.append(fast && !last ? "device half4 *o [[buffer(3)]]" : "texture2d_array<half, access::write> o [[texture(0)]]")
        for (j, i) in (l.in + (l.add.map { [$0] } ?? [])).enumerated() {
            args.append(i < 0 ? "texture2d<half, access::read> t\(j) [[texture(\(1 + j))]]"
                : fast ? "device const half4 *t\(j) [[buffer(\(4 + j))]]" : "texture2d_array<half, access::read> t\(j) [[texture(\(1 + j))]]")
        }
        var s = "kernel void layer\(n)(\(args.joined(separator: ", ")), uint2 g [[thread_position_in_grid]]) {\n  int2 p = int2(g); if (any(p >= size.xy)) return;\n"
        for t in 0..<taps {
            let d = l.k == 1 ? "p" : "p + int2(\(t % 3 - 1), \(t / 3 - 1))"
            s += "  uint2 c\(t) = uint2(clamp(\(d), int2(0), size.xy - 1));\n"
            if fast { s += "  int f\(t) = (p.y + \(t / 3)) * size.z + p.x + \(t % 3);\n" }
        }
        // Порядок четвёрок — как у весов: слой за слоем, у crelu сперва плюсы, потом минусы
        var base = 0
        for (j, i) in l.in.enumerated() {
            let quads = i < 0 ? 1 : file.layers[i].out / 4
            for q in 0..<quads { for t in 0..<taps {
                let x = i < 0 ? (file.input == .luma ? "half4(t\(j).read(c\(t)).a, 0, 0, 0)" : "half4(t\(j).read(c\(t)).rgb, 0)")
                    : fast ? "t\(j)[f\(t) * \(quads) + \(q)]" : "t\(j).read(c\(t), \(q))"
                switch l.act {
                case .none: s += "  half4 x\(base + q)_\(t) = \(x);\n"
                case .relu: s += "  half4 x\(base + q)_\(t) = max(\(x), 0.0h);\n"
                case .crelu: s += "  half4 r\(base + q)_\(t) = \(x), x\(base + q)_\(t) = max(r\(base + q)_\(t), 0.0h), x\(base + quads + q)_\(t) = max(-r\(base + q)_\(t), 0.0h);\n"
                }
            } }
            base += quads * (l.act == .crelu ? 2 : 1)
        }
        for k in 0..<outs {
            s += "  { half4 s = b[\(k)];\n"
            for q in 0..<all { for t in 0..<taps { s += "    s += w[\((k * all + q) * taps + t)] * x\(q)_\(t);\n" } }
            if l.add != nil { s += "    s += t\(l.in.count).read(uint2(p), \(k));\n" }
            if fast, !last { s += "    o[((p.y + 1) * size.z + p.x + 1) * \(outs) + \(k)] = \(file.cut(n) ? "max(s, 0.0h)" : "s"); }\n" } else { s += "    o.write(s, uint2(p), \(k)); }\n" }
        }
        return s + "}"
    }

    /// Слой 3×3 матрицами 8×8: группа считает 16 точек строки, каждый поток держит по два числа каждой матрицы.
    private func eights(_ n: Int) -> String {
        let l = file.layers[n], b = l.out / 8, quads = l.out / 4
        var s = """
        kernel void layer\(n)(device const half *w [[buffer(0)]], constant half4 *b [[buffer(1)]], constant int4 &size [[buffer(2)]], device half4 *o [[buffer(3)]],
                       device const half *a [[buffer(4)]]\(l.add == nil ? "" : ", device const half4 *plus [[buffer(5)]]"), threadgroup half *q [[threadgroup(0)]],
                       uint2 g [[threadgroup_position_in_grid]], uint n [[thread_index_in_simdgroup]]) {
          device const half *p = a + (int(g.y) * size.z + int(g.x) * 16) * \(l.out); int row = size.z * \(l.out);
          simdgroup_half8x8 m;

        """
        for x in 0..<2 { for k in 0..<b { s += "  simdgroup_half8x8 s\(x)\(k) = simdgroup_half8x8(0.0h);\n" } }
        for t in 0..<9 { for i in 0..<b {
            s += "  {\n"
            for x in 0..<2 { s += "    simdgroup_half8x8 d\(x); simdgroup_load(d\(x), p + \(t / 3) * row + \((t % 3 + x * 8) * l.out + i * 8), \(l.out));\n" }
            for k in 0..<b {
                s += "    simdgroup_load(m, w + \(((t * b + i) * b + k) * 64), 8);\n"
                for x in 0..<2 { s += "    simdgroup_multiply_accumulate(s\(x)\(k), d\(x), m, s\(x)\(k));\n" }
            }
            s += "  }\n"
        } }
        for x in 0..<2 { for k in 0..<b { s += "  simdgroup_store(s\(x)\(k), q + \(x * 8 * l.out + k * 8), \(l.out));\n" } }
        // Смещения, прибавка и обрезка — по числам: у матриц 8×8 таких действий нет
        s += """
          threadgroup_barrier(mem_flags::mem_threadgroup);
          threadgroup half4 *r = (threadgroup half4 *)q; int to = ((int(g.y) + 1) * size.z + int(g.x) * 16 + 1) * \(quads);
          for (uint i = n; i < \(16 * quads); i += 32) {
            half4 v = r[i] + b[i % \(quads)]\(l.add == nil ? "" : " + plus[to + int(i)]");
            o[to + int(i)] = \(file.cut(n) ? "max(v, 0.0h)" : "v");
          }
        }
        """
        return s
    }

    /// Чёткость — от сети, цвет — из исходного кадра. Меньше чем вдвое — усредняем, иначе рябит.
    private var picture: String { """
    vertex float4 corner(uint i [[vertex_id]]) { return float4(float(i & 1) * 4 - 1, float(i >> 1) * 4 - 1, 0, 1); }
    fragment half4 picture(float4 at [[position]], texture2d<half> frame [[texture(0)]], texture2d_array<half, access::read> net [[texture(1)]], constant float2 &scale [[buffer(0)]]) {
      constexpr sampler s(filter::linear, address::clamp_to_edge);
      float2 size = float2(frame.get_width(), frame.get_height()), uv = at.xy / (size * scale);
      half4 base = frame.sample(s, uv);
      float2 p = uv * size * 2 - 0.5, r = max(float2(1), 2 / scale);
      int2 edge = int2(size) * 2 - 1, lo = int2(ceil(p - r + 1e-4)), hi = int2(floor(p + r - 1e-4));
      float sum = 0, all = 0;
      for (int y = lo.y; y <= hi.y; y++) for (int x = lo.x; x <= hi.x; x++) {
        int2 c = clamp(int2(x, y), int2(0), edge);
        float2 k = 1 - abs(float2(x, y) - p) / r;
        float v = net.read(uint2(c / 2), 0)[(c.y & 1) * 2 + (c.x & 1)];
        sum += \(file.input == .luma ? "saturate(v)" : "v") * k.x * k.y; all += k.x * k.y;
      }
      return half4(saturate(base.rgb + half(sum / all)\(file.input == .luma ? " - base.a" : "")), 1);
    }
    """ }
}

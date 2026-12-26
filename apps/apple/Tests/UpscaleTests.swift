import CoreVideo
import Foundation
import Metal
import Testing

private final class Here {}
private func stored(_ folder: String, _ name: String) throws -> Data {
    try Data(contentsOf: #require(Bundle(for: Here.self).resourceURL).appending(path: "\(folder)/\(name)"))
}

@Suite struct UpscaleTests {
    static let files = ["light", "fine", "fine-clean", "max", "max-clean"]

    // MARK: Файл

    @Test(arguments: files) func file(_ name: String) throws {
        let f = try UpscaleFile(stored("upscale", "\(name).nn"))
        #expect(f.input == (name == "light" ? .rgb : .luma) && f.layers.count == (name == "light" ? 8 : 7))
        // Веса лежат подряд, без щелей и лишнего
        var at = 0
        for l in f.layers { #expect(l.at == at); at += f.matrices(l) * 16 + l.out }
        #expect(at == f.weights.count)
        #expect(f.chain == (name != "light"))
    }
    /// В памяти только живое: у ArtCNN первый слой ждёт предпоследнего, остальные меняются местами
    @Test func memory() throws {
        #expect(try UpscaleFile(stored("upscale", "max.nn")).places == [0, 1, 2, 1, 2, 1, 3])
        #expect(try UpscaleFile(stored("upscale", "light.nn")).places == Array(0..<8))
    }
    @Test func brokenFile() throws {
        let good = try stored("upscale", "fine.nn")
        for bad in [Data(), Data("DCNN".utf8), Data(good.dropFirst()), good.prefix(200), good.prefix(good.count - 2), Data("DCNN".utf8) + Data([255, 255, 255, 255])] {
            #expect(throws: (any Error).self) { try UpscaleFile(bad) }
        }
        // Слой, который читает сам себя
        let text = #"{"input":"luma","layers":[{"in":[0],"act":"none","k":1,"out":4,"add":null,"at":0}]}  "#
        #expect(throws: (any Error).self) { try UpscaleFile(Data("DCNN".utf8) + Data([UInt8(text.utf8.count), 0, 0, 0]) + Data(text.utf8) + Data(count: 40)) }
    }

    // MARK: Видеокарта

    /// Тот же кадр, что у всех исполнителей: tools/upscale/samples.py
    @Test(.enabled(if: UpscaleGPU.device != nil), arguments: files, [false, true]) func sample(_ name: String, plain: Bool) throws {
        let gpu = try UpscaleGPU(UpscaleFile(stored("upscale", "\(name).nn")), format: .bgra8Unorm, plain: plain)
        let source = try [UInt8](stored("samples", "in.rgb")), want = try [UInt8](stored("samples", "\(name).rgb"))
        var made: CVPixelBuffer?
        CVPixelBufferCreate(nil, 64, 48, kCVPixelFormatType_32BGRA, [kCVPixelBufferIOSurfacePropertiesKey: [String: Any](), kCVPixelBufferMetalCompatibilityKey: true] as CFDictionary, &made)
        let pixels = try #require(made)
        CVPixelBufferLockBaseAddress(pixels, [])
        let base = try #require(CVPixelBufferGetBaseAddress(pixels)).assumingMemoryBound(to: UInt8.self), line = CVPixelBufferGetBytesPerRow(pixels)
        for i in 0..<64 * 48 { for c in 0..<3 { base[i / 64 * line + i % 64 * 4 + 2 - c] = source[i * 3 + c] } }
        CVPixelBufferUnlockBaseAddress(pixels, [])

        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: 128, height: 96, mipmapped: false)
        (d.usage, d.storageMode) = (.renderTarget, .shared)
        let target = try #require(gpu.device.makeTexture(descriptor: d)), commands = try #require(gpu.device.makeCommandQueue()?.makeCommandBuffer())
        try gpu.run(pixels, commands)
        try gpu.draw(commands, to: target)
        commands.commit()
        commands.waitUntilCompleted()
        #expect(commands.error == nil)
        var out = [UInt8](repeating: 0, count: 128 * 96 * 4)
        target.getBytes(&out, bytesPerRow: 512, from: MTLRegionMake2D(0, 0, 128, 96), mipmapLevel: 0)
        let worst = (0..<128 * 96 * 3).reduce(0) { max($0, abs(Int(out[$1 / 3 * 4 + 2 - $1 % 3]) - Int(want[$1]))) }
        #expect(worst <= 3, "\(name): расхождение \(worst)")
    }

    // MARK: Правила

    @Test func choices() {
        #expect(UpscaleNet.max.lighter == .fine && UpscaleNet.fine.lighter == .light && UpscaleNet.light.lighter == nil)
        #expect(UpscaleNet.light.file(clean: true) == "light" && UpscaleNet.max.file(clean: true) == "max-clean" && UpscaleNet.fine.file(clean: false) == "fine")
        #expect(UpscaleMode.auto.cleans && UpscaleMode.max.cleans && !UpscaleMode.light.cleans && !UpscaleMode.off.cleans)
        #expect(Upscale.suits(anime: true, genres: []) && Upscale.suits(anime: false, genres: ["Драма", "Мультфильм"]))
        #expect(Upscale.suits(anime: false, genres: ["Animation"]) && !Upscale.suits(anime: false, genres: ["Драма"]))
    }
    /// Половина кадра на сеть: остальное — экрану, интерфейсу и запасу
    @Test func auto() {
        #expect(Upscale.fit(fineMs: 5, frameMs: 41.7, ceiling: .max) == .max)
        #expect(Upscale.fit(fineMs: 5, frameMs: 41.7, ceiling: .fine) == .fine)
        #expect(Upscale.fit(fineMs: 8, frameMs: 41.7, ceiling: .max) == .fine)
        // Выбрали «Максимальное», а тянет только лёгкую: M1 и кадр 1080p
        #expect(Upscale.fit(fineMs: 30, frameMs: 41.7, ceiling: .max) == .light)
        // Вдвое быстрее — вдвое меньше времени
        #expect(Upscale.fit(fineMs: 12, frameMs: 41.7 / 2, ceiling: .max) == .light)
    }
    /// Предел — у кадра своего размера; об одном и том же говорим один раз
    @Test func limits() {
        var l = Upscale.Limits()
        #expect(l.net(1920, 1080) == .max)
        let told = [l.lower(1920, 1080, to: .fine), l.lower(1920, 1080, to: .fine), l.lower(1920, 1080, to: nil), l.lower(1920, 1080, to: nil)]
        #expect(told == [true, false, true, false])
        #expect(l.net(1920, 1080) == .light && l.net(1280, 720) == .max)
        #expect(Upscale.Limits(l.saved) == l)
    }
    @Test func account() throws {
        let decode = { (s: String) in try JSONDecoder().decode(UpscaleSettings.self, from: Data(s.utf8)) }
        #expect(try decode(#"{"mode":"fine","clean":true}"#) == UpscaleSettings(mode: .fine, clean: true))
        // Режим, о котором узнает только следующая версия
        #expect(try decode(#"{"mode":"ultra","clean":false}"#).mode == .off)
    }
    @Test func pace() {
        func run(_ ms: Double, _ seconds: Double, missed: (Int) -> Bool = { _ in false }) -> Double? {
            var p = Upscale.Pace()
            for i in 0..<Int(seconds * 24) { if p.tooSlow(ms: ms, frameMs: 41.7, missed: missed(i), at: Double(i) / 24) { return Double(i) / 24 } }
            return nil
        }
        #expect(run(30, 60) == nil)
        // Больше трёх четвертей кадра — экрану уже тесно
        #expect(run(34, 60) != nil)
        // Одиночные пропуски — не повод
        #expect(run(30, 60) { $0 % 24 == 0 } == nil)
        #expect(run(60, 60).map { 3...3.5 ~= $0 } == true)
        // Заминка в две секунды прощается, пауза обнуляет счёт
        var p = Upscale.Pace()
        for from in [0.0, 10] { for i in 0..<48 {
            let slow = p.tooSlow(ms: 60, frameMs: 41.7, missed: false, at: from + Double(i) / 24)
            #expect(!slow)
        } }
    }
}

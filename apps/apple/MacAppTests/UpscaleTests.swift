import AppKit
@testable import DalyCinema
import SwiftUI
import Testing

private let env = ProcessInfo.processInfo.environment

/// Улучшение картинки в настоящем окне. TEST_RUNNER_CLIPS — адрес папки с роликами, TEST_RUNNER_CLIP — ролик, TEST_RUNNER_NETS — сети через
/// запятую, «off» — обычный слой. Кадр видео изнутри не снять: тест печатает номер окна, а снимают снаружи — screencapture -l.
@MainActor
@Suite(.serialized, .enabled(if: env["CLIPS"] != nil))
struct UpscaleTests {
    @Test func stand() async throws {
        let app = AppDelegate.model!, hold = env["HOLD"].flatMap(Double.init) ?? 6
        UserDefaults.standard.register(defaults: ["silent": true, "open": "play:saito", "mockBase": env["CLIPS"]!, "mockUrl": env["CLIP"] ?? "/a1080.mp4", "at": env["AT"] ?? "4000", "upscaleLog": env["LOG"] != nil])
        UserDefaults.standard.removeObject(forKey: "upscaleLimits")
        await app.launch(with: APIClient(base: MockTransport.base, token: "mock", transport: MockTransport(scenario: "full")))
        let w = try #require(NSApp.windows.first { $0.identifier?.rawValue.hasPrefix("main") == true })
        w.setFrame(NSRect(x: 0, y: 40, width: env["WIDTH"].flatMap(Double.init) ?? 1500, height: 900), display: true)
        w.orderFrontRegardless()
        try await Task.sleep(for: .seconds(4))
        let p = try #require(app.player)
        print("ОКНО \(w.windowNumber) \(w.frame.size) x\(w.backingScaleFactor)")
        // На паузе один и тот же кадр: по нему сравнивают цвет
        if env["PAUSE"] != nil { p.pause(); p.seek(to: 9000) }
        for name in (env["NETS"] ?? "off,light,fine,max").split(separator: ",").map(String.init) {
            let clean = name.hasSuffix("-clean")
            p.upscale.choose(clean: clean)
            p.upscale.choose(UpscaleMode(rawValue: name.replacing("-clean", with: "")) ?? .off)
            try await Task.sleep(for: .seconds(hold / 2))
            print("СНИМОК \(name)")
            try await Task.sleep(for: .seconds(hold / 2))
            print("ЗАМЕР \(name): \(p.upscale.stats ?? "-") | почему \(p.upscale.why.map { "\($0)" } ?? "-") | показан \(p.upscale.view.shown) | место \(p.positionMs) | память \(Self.memory()) МБ")
        }
        // Туда-сюда: сети, перемотка, размер окна, вид кадра. Память не должна расти
        for i in 0..<(env["CYCLES"].flatMap(Int.init) ?? 0) {
            p.upscale.choose([.light, .fine, .off, .auto][i % 4])
            p.seek(to: 4000 + i % 5 * 6000)
            w.setFrame(NSRect(x: 0, y: 40, width: 1100 + i % 3 * 200, height: 900 - i % 2 * 150), display: true)
            p.filled = i % 3 == 0
            try await Task.sleep(for: .seconds(1.2))
            if i % 8 == 7 { print("ЗАМЕР круг \(i + 1): \(p.upscale.stats ?? "-") | показан \(p.upscale.view.shown) | память \(Self.memory()) МБ") }
        }
        await app.closePlayer()
        try await Task.sleep(for: .seconds(1))
        print("ПОСЛЕ: память \(Self.memory()) МБ")
    }
    private static func memory() -> Int {
        var info = task_vm_info_data_t(), n = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / 4)
        _ = withUnsafeMutablePointer(to: &info) { $0.withMemoryRebound(to: integer_t.self, capacity: Int(n)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &n) } }
        return Int(info.phys_footprint / 1_048_576)
    }
}

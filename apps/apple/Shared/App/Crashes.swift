import Foundation
#if canImport(MetricKit) && !os(tvOS)
import MetricKit

/// Сбои рассказывает сама система при следующем запуске. Уходят своему серверу, если это включил администратор и не выключил человек.
final class Crashes: NSObject, MXMetricManagerSubscriber, Sendable {
    static let shared = Crashes()
    @MainActor private static var waiting: [Crash] = []
    @MainActor private static weak var app: AppModel?

    @MainActor static func start(_ model: AppModel) {
        _ = Trail.before
        if app == nil { MXMetricManager.shared.add(shared) }
        app = model
        send()
    }

    #if !os(macOS)
    func didReceive(_: [MXMetricPayload]) {}
    #endif
    func didReceive(_ payloads: [MXDiagnosticPayload]) {
        let found = payloads.flatMap { $0.crashDiagnostics ?? [] }.compactMap(Crash.init)
        guard !found.isEmpty else { return }
        Task { @MainActor in
            Self.waiting += found.suffix(3)
            Self.send()
        }
    }

    @MainActor private static func send() {
        guard let app, let api = app.api, let me = app.me, !waiting.isEmpty else { return }
        let list = waiting
        waiting = []
        guard me.errors == true, app.settings?.shareProblems != false else { return }
        Task {
            for var c in list {
                c.trail = Trail.before
                c.screen = c.trail.last { $0.kind == "screen" }?.what
                try? await api.call("POST", "/api/errors", c)
            }
        }
    }
}

extension Crash {
    init?(_ d: MXCrashDiagnostic) {
        let frames = Self.frames(d.callStackTree.jsonRepresentation())
        guard !frames.isEmpty else { return nil }
        self.init(kind: Self.names[d.signal?.int32Value ?? 0] ?? "Crash", message: d.terminationReason ?? "", frames: frames,
                  app: "\(d.applicationVersion) (\(d.metaData.applicationBuildVersion))", system: About.system)
    }
    private static let names: [Int32: String] = [SIGABRT: "SIGABRT", SIGBUS: "SIGBUS", SIGFPE: "SIGFPE", SIGILL: "SIGILL", SIGKILL: "SIGKILL", SIGSEGV: "SIGSEGV", SIGTRAP: "SIGTRAP"]
}
#else
/// На Apple TV система о сбоях не рассказывает.
enum Crashes { @MainActor static func start(_: AppModel) {} }
#endif

/// Тело POST /api/errors.
struct Crash: Encodable, Sendable {
    struct Image: Encodable, Sendable { var name: String; var uuid: String; var base: UInt64 }
    struct Frame: Encodable, Sendable { var address: UInt64; var image: Image }
    var kind: String
    var message: String
    var frames: [Frame]
    var crash = true
    var app: String
    var system: String
    var trail: [Trail.Step] = []
    var screen: String?

    /// Как это записывает система: снаружи — место сбоя, внутри — кто его вызвал
    private struct Tree: Decodable {
        struct Stack: Decodable { var threadAttributed: Bool?; var callStackRootFrames: [Node] }
        struct Node: Decodable { var binaryUUID: String?; var offsetIntoBinaryTextSegment: UInt64?; var binaryName: String?; var address: UInt64?; var subFrames: [Node]? }
        var callStacks: [Stack]
    }
    static func frames(_ json: Data) -> [Frame] {
        guard let tree = try? JSONDecoder().decode(Tree.self, from: json) else { return [] }
        var node = (tree.callStacks.first { $0.threadAttributed == true } ?? tree.callStacks.first)?.callStackRootFrames.first
        var out: [Frame] = []
        while let n = node, out.count < 100 {
            if let a = n.address, let id = n.binaryUUID, let shift = n.offsetIntoBinaryTextSegment, shift <= a {
                out.append(Frame(address: a, image: Image(name: n.binaryName ?? "", uuid: id, base: a - shift)))
            }
            node = n.subFrames?.first
        }
        return out
    }
}

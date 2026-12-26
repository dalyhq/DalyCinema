#if DEBUG
import Foundation

/// Помощник встроенных данных: `-mock agent -agentState online|connecting|offline|replaced|bad_token|other|off|missing`.
/// Личный — те же слова в `-ownState`.
@MainActor
final class MockAgent: AgentRunning {
    var onEvent: ((AgentEvent) -> Void)?
    private var play: Task<Void, Never>?
    private let key: String
    private init(_ key: String) { self.key = key }
    private var state: String { UserDefaults.standard.string(forKey: key) ?? "off" }

    static func parts(_ kind: AgentModel.Kind) -> ((any AgentRunning)?, AgentVault) {
        let a = MockAgent(kind == .own ? "ownState" : "agentState")
        return (a.state == "missing" ? nil : a, .memory(["off", "other", "missing"].contains(a.state) ? nil : AgentToken(id: "mine", token: "mock")))
    }
    func start(_ config: AgentConfig) {
        play?.cancel()
        play = Task {
            try? await Task.sleep(for: .milliseconds(400))
            guard !Task.isCancelled else { return }
            switch state {
            case "connecting": break
            case "offline": onEvent?(.state(.offline, .unreachable))
            case "replaced", "bad_token": onEvent?(.state(.refused, AgentReason(rawValue: state)))
            default:
                onEvent?(.state(.online, nil))
                try? await Task.sleep(for: .seconds(1.5))
                guard !Task.isCancelled else { return }
                onEvent?(.request(source: L("Северная полка"), host: "shelf.example", ok: true))
                onEvent?(.request(source: L("Архив радиоспектаклей"), host: "radio.example", ok: false))
            }
        }
    }
    func stop() { play?.cancel() }
}
#endif

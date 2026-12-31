#if DEBUG
import Foundation

/// Помощник DalyHub встроенных данных: `-mock agent -hub YES -homeState off|online|wave|standby|offline|unlinked|foreign`.
@MainActor
final class MockHome: HomeRunning {
    static var current: MockHome? { UserDefaults.standard.bool(forKey: "hub") ? MockHome() : nil }
    static let me = "00000000-0000-0000-0000-000000000001"
    var onLine: ((String) -> Void)?
    private var state = UserDefaults.standard.string(forKey: "homeState") ?? "off"
    private var open = ["homeNetwork": false, "thisComputer": false]

    func start(_ arguments: [String], _ line: Data) { say() }
    func stop() {}
    func left() async {}
    func send(_ line: Data) {
        guard let j = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else { return }
        switch j["type"] as? String {
        case "register": return onLine?(#"{"type":"register","fingerprint":"mock","name":"Mac Миры","os":"macOS","sub":null}"#) ?? ()
        case "link": state = "online"
        case "set":
            if let on = j["enabled"] as? Bool { state = on ? "online" : "off" }
            for k in open.keys { if let on = j[k] as? Bool { open[k] = on } }
        default: return
        }
        say()
    }
    private func say() {
        let known = ["wave": "active", "online": "active", "foreign": "active", "unlinked": "refused", "off": "unlinked"]
        var j: [String: Any] = ["type": "status", "state": known[state] ?? state, "here": state != "wave", "hostApp": state == "wave" ? "DalyWave" : "DalyCinema", "others": [String]()]
        for (k, v) in open { j[k] = v }
        if state != "off" { j["sub"] = state == "foreign" ? "00000000-0000-0000-0000-000000000002" : Self.me }
        if state == "standby" { j["primary"] = "Mac mini в гостиной" }
        if state == "unlinked" { j["reason"] = "unlinked" }
        guard let d = try? JSONSerialization.data(withJSONObject: j) else { return }
        let line = String(decoding: d, as: UTF8.self)
        Task { onLine?(line) }
    }
}
#endif

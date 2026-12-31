import SwiftUI

/// Настройки → «Домашний агент»: сервер подключён к DalyHub, и этим Mac распоряжается Хаб.
struct HomeSwitch: View {
    let agent: HomeAgent

    var body: some View {
        Section {
            Toggle(AgentText.use, isOn: Binding { agent.enabled } set: { on in if on { Task { await agent.turnOn() } } else { agent.turnOff() } })
                .tint(.amber).disabled(agent.busy)
            if agent.status != .off { state }
        } footer: { AgentNote(agent.foreign ? HomeText.foreign : HomeText.about) }
        if agent.enabled {
            Section {
                Toggle(AgentText.home, isOn: Binding { agent.homeNetwork } set: { agent.allow(homeNetwork: $0) }).tint(.amber)
                Toggle(AgentText.computer, isOn: Binding { agent.thisComputer } set: { agent.allow(thisComputer: $0) }).tint(.amber)
            } header: { Text(AgentText.access) } footer: { AgentNote(AgentText.accessNote) }
        }
    }

    /// Не имя дома: «Дом у озера не отвечает» — не о программе
    private let hub = "DalyHub"
    private var state: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                AgentDot(status: agent.status)
                Text(AgentText.status(agent.status)).foregroundStyle(Color.text1)
                Spacer()
                switch agent.status {
                case .paused: AgentQuiet(AgentText.resume) { agent.pause(false) }
                case .refused(.badToken): AgentQuiet(AgentText.connect) { Task { await agent.turnOn() } }
                default: EmptyView()
                }
            }
            if let note { AgentNote(note).padding(.leading, 18) }
        }
        .accessibilityElement(children: .contain)
    }
    private var note: String? {
        if let why = HomeText.why(agent.status, primary: agent.seen?.primary, hub: hub) { return why }
        guard let s = agent.seen, agent.status == .online, !s.here, let app = s.hostApp, !app.isEmpty else { return nil }
        return HomeText.through(app)
    }
}

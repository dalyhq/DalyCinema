import ServiceManagement
import SwiftUI

/// Настройки → «Общий агент». Только Mac и только администратор.
struct AgentScreen: View {
    @Environment(AppModel.self) private var app
    @Environment(\.openURL) private var openURL
    private var agent: AgentModel { app.agent }

    var body: some View {
        Form {
            AgentSwitch(agent: agent)
            if agent.enabled {
                // Отказали — через этот Mac никто и не ходит
                if case .refused = agent.status {} else { through }
                Section {
                    Toggle(AgentText.home, isOn: Binding { agent.homeNetwork } set: { agent.allow(homeNetwork: $0) }).tint(.amber)
                    Toggle(AgentText.computer, isOn: Binding { agent.thisComputer } set: { agent.allow(thisComputer: $0) }).tint(.amber)
                } header: { Text(AgentText.access) } footer: { AgentNote(AgentText.accessNote) }
                AgentLogin(agent: agent)
            }
        }
        .font(.onest(15))
        .formStyle(.grouped).tint(.text2).scrollContentBackground(.hidden)
        .background(.black)
        .navigationTitle(AgentText.title(.shared))
        .animation(.easeOut(duration: 0.24), value: agent.enabled)
        .confirmationDialog(AgentText.other(agent.asking?.host), isPresented: Binding { agent.asking != nil } set: { if !$0 { agent.asking = nil } }, titleVisibility: .visible) {
            Button(AgentText.connect) { Task { await agent.turnOn(replacing: true) } }
            Button(AgentText.cancel, role: .cancel) {}
        } message: { Text(AgentText.otherNote) }
        .task {
            agent.refreshLogin()
            // Источники отмечают на сайте, рядом с открытым приложением
            while !Task.isCancelled { await agent.refresh(); try? await Task.sleep(for: .seconds(15)) }
        }
    }

    private var through: some View {
        Section(AgentText.through) {
            if let list = agent.sources {
                ForEach(list) { s in
                    HStack {
                        Text(s.name).foregroundStyle(Color.text1)
                        Spacer()
                        if let seen = s.seen { Text(seen.ok ? seen.host : "\(seen.host) \(AgentText.failed)").font(.onest(13)).foregroundStyle(Color.text3) }
                    }
                    .accessibilityElement(children: .combine)
                }
                if list.isEmpty { AgentNote(AgentText.nobody) }
            } else { ProgressView().controlSize(.small) }
            if let url = app.api?.resolve("/admin/sources") { AgentQuiet(AgentText.site) { openURL(url) } }
        }
    }
}

/// Включить одним нажатием: токен приложение берёт само
struct AgentSwitch: View {
    let agent: AgentModel
    var body: some View {
        Section {
            Toggle(AgentText.use, isOn: Binding { agent.enabled } set: { on in Task { if on { await agent.turnOn() } else { await agent.turnOff() } } })
                .tint(.amber).disabled(agent.busy || ((!agent.available || !agent.secure) && !agent.enabled))
            if agent.enabled { state }
        } footer: { AgentNote(!agent.available ? AgentText.missing : agent.secure ? AgentText.about(agent.kind) : AgentText.insecure) }
    }

    private var state: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                AgentDot(status: agent.status)
                Text(AgentText.status(agent.status)).foregroundStyle(Color.text1)
                Spacer()
                switch agent.status {
                case .replaced, .refused(.badToken): AgentQuiet(AgentText.connect) { Task { await agent.turnOn() } }
                case .paused: AgentQuiet(AgentText.resume) { agent.pause(false) }
                case .online, .connecting, .offline: AgentQuiet(AgentText.pause) { agent.pause(true) }
                default: EmptyView()
                }
            }
            if let why = AgentText.why(agent.status, host: agent.info?.host, own: agent.kind == .own) { AgentNote(why).padding(.leading, 18) }
        }
        .accessibilityElement(children: .contain)
    }
}

struct AgentLogin: View {
    let agent: AgentModel
    var body: some View {
        Section {
            Toggle(AgentText.login, isOn: Binding { agent.atLogin } set: { agent.launch(atLogin: $0) }).tint(.amber)
            if agent.loginBlocked { AgentQuiet(AgentText.loginBlocked) { SMAppService.openSystemSettingsLoginItems() } }
        } footer: { AgentNote(AgentText.loginNote) }
    }
}

struct AgentNote: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View { Text(text).font(.onest(13)).foregroundStyle(Color.text3).fixedSize(horizontal: false, vertical: true) }
}
struct AgentQuiet: View {
    let name: String, run: () -> Void
    init(_ name: String, _ run: @escaping () -> Void) { (self.name, self.run) = (name, run) }
    var body: some View { Button(name, action: run).buttonStyle(.plain).foregroundStyle(Color.text2) }
}

/// Состояние формой, а не цветом: полный кружок — на связи, пустой — нет.
struct AgentDot: View {
    let status: AgentModel.Status
    var body: some View {
        Group {
            switch status {
            case .online: Circle().fill(Color.text1)
            case let s where s.isTrouble: Image(systemName: "exclamationmark").font(.system(size: 11, weight: .bold)).foregroundStyle(Color.text1)
            default: Circle().strokeBorder(Color.text3, lineWidth: 1.5)
            }
        }
        .frame(width: 8, height: 8).accessibilityHidden(true)
    }
}

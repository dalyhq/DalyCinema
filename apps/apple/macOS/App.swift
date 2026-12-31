import SwiftUI

@main
struct DalyCinemaApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @State private var app: AppModel
    @Environment(\.openWindow) private var openWindow

    init() {
        Fonts.register()
        let model = AppModel()
        _app = State(initialValue: model)
        AppDelegate.model = model
    }
    var body: some Scene {
        Window("DalyCinema", id: "main") {
            RootView().environment(app).frame(minWidth: 860, minHeight: 560)
                .onAppear { NSApp.setActivationPolicy(.regular) }
        }
        .defaultSize(width: 1280, height: 800)
        .commands { PlayerCommands(app: app) }
        MenuBarExtra(isInserted: Binding { app.agents.contains(where: \.enabled) || app.homeAgent.holds } set: { _ in }) {
            AgentMenu(agents: app.agents, home: app.homeAgent) {
                NSApp.setActivationPolicy(.regular)
                openWindow(id: "main")
                NSApp.activate()
            }
        } label: { Image(nsImage: AgentMenu.icon(AgentMenu.overall(app.agents, app.homeAgent))) }
    }
}

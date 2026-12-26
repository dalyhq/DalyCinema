import SwiftUI

@main
struct DalyCinemaApp: App {
    @UIApplicationDelegateAdaptor(PushDelegate.self) private var delegate
    @State private var app: AppModel
    init() {
        Fonts.register()
        Theme.apply()
        let model = AppModel()
        _app = State(initialValue: model)
        PushDelegate.model = model
    }
    var body: some Scene {
        WindowGroup { RootView().environment(app) }
            .commands { PlayerCommands(app: app) }
    }
}

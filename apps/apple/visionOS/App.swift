import SwiftUI

@main
struct DalyCinemaApp: App {
    @UIApplicationDelegateAdaptor(PushDelegate.self) private var delegate
    @State private var app: AppModel
    @State private var hall = Hall()
    init() {
        Fonts.register()
        Theme.apply()
        let model = AppModel()
        _app = State(initialValue: model)
        PushDelegate.model = model
    }
    var body: some Scene {
        // Одно: плеер занимает его целиком, а двух просмотров сразу не бывает
        Window(Text(verbatim: "DalyCinema"), id: Scenes.main) { RootView().environment(app).environment(hall) }
            .defaultSize(width: 1280, height: 800)
        WindowGroup(id: Scenes.title, for: TitleWindow.self) { t in
            if let t = t.wrappedValue { TitleWindowScreen(title: t).environment(app).environment(hall) }
        }
        .defaultSize(width: 960, height: 800)
        .restorationBehavior(.disabled)
        .defaultLaunchBehavior(.suppressed)
        .defaultWindowPlacement { _, context in WindowPlacement(context.windows.first { $0.id == Scenes.main }.map { .trailing($0) }) }
        Window(Text(L("Вместе")), id: Scenes.room) { RoomWindow().environment(app) }
            .defaultSize(width: 440, height: 760)
            .restorationBehavior(.disabled)
            .defaultLaunchBehavior(.suppressed)
            .defaultWindowPlacement { _, context in WindowPlacement(context.windows.first { $0.id == Scenes.main }.map { .trailing($0) }) }
        ImmersiveSpace(id: Scenes.hall) { HallView().environment(hall) }
            // Колёсиком на шлеме зал можно отодвинуть и увидеть комнату
            .immersionStyle(selection: .constant(.progressive(0.3...1, initialAmount: 1)), in: .progressive(0.3...1, initialAmount: 1))
            .immersiveContentBrightness(.dark)
    }
}

enum Scenes {
    static let main = "main", title = "title", room = "room", hall = "hall"
}

/// Страница тайтла в своём окне: каталог при этом остаётся на месте.
struct TitleWindow: Codable, Hashable { var id: String }

import SwiftUI

/// «Мои сериалы» сверху раздела. Нечего показать — полки нет.
struct MyShowsRow: View {
    let shows: [MyShow]
    var body: some View {
        if !shows.isEmpty {
            VStack(alignment: .leading, spacing: Metrics.scale > 1 ? 0 : 12) {
                ShelfHeader(title: L("Мои сериалы"))
                ShelfRow { ForEach(shows) { MyShowCard(show: $0) } }
            }
        }
    }
    static func fetch(_ api: APIClient, _ scope: Scope) async throws -> [MyShow] {
        // Старый сервер этого не умеет
        do { return try await api.get("/api/watching", ["section": scope.rawValue]) } catch let e as APIError where e.isNotFound { return [] }
    }
}

struct MyShowCard: View {
    let show: MyShow
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open

    var body: some View {
        let text = Format.show(show)
        MediaCard(image: show.still ?? show.title.backdrop ?? show.title.poster, width: Metrics.still, aspect: 16 / 9, title: show.title.title, sub: Format.brief(show),
                  label: (show.target == nil ? "" : L("Смотреть, ")) + "\(show.title.title), \(text.sub), \(text.note)", action: run) {
            ZStack {
                // Чего включить нельзя, то тише
                if show.target == nil { Color.black.opacity(0.45) }
                switch show.state {
                case .play: Image(systemName: "play.fill").font(.system(size: 26 * Metrics.scale)).foregroundStyle(.white.opacity(0.92)).shadow(radius: 10)
                case .absent, .wait: EmptyView()
                }
                if let t = show.target, t.positionMs > 0 {
                    ProgressLine(value: t.progress).padding(10 * Metrics.scale).frame(maxHeight: .infinity, alignment: .bottom)
                }
            }
        }
        .contextMenu {
            if let t = show.target { Button(L("Смотреть"), systemImage: "play") { app.play(t) } }
            RecallMenuButton(target: show.target, title: show.title.title)
            Button(L("Подробнее"), systemImage: "info.circle") { info() }
            if let e = show.target?.episodeId {
                Button(L("Отметить серию просмотренной"), systemImage: "checkmark.circle") { Task { await app.setWatched(show.id, true, episodeId: e) } }
            }
            Button(L("Отложить"), systemImage: "pause.circle") { Task { await app.setStatus(show.id, "paused") } }
            Button(L("Бросить"), systemImage: "xmark.circle") { Task { await app.setStatus(show.id, "dropped") } }
        }
    }
    private func run() { if let t = show.target { app.play(t) } else { info() } }
    private func info() { open(.title(show.id, card: show.title)) }
}

extension AppModel {
    /// Отложенное и брошенное уходят из «Моих сериалов» и «Продолжить»
    func setStatus(_ id: String, _ status: String) async {
        do { try await api?.call("PUT", "/api/titles/\(id)/status", JSONBody(["status": .string(status)])); touch() } catch { handle(error) }
    }
}

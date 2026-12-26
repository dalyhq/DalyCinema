import SwiftUI

/// «Без спойлеров»: что прячем, решают модели, здесь — настройка человека и то, что он уже открыл.
extension AppModel {
    private var strict: Bool { me?.settings.noSpoilers == true }
    func hides(_ e: Episode) -> Bool { strict && e.unseen && !revealed.contains(e.id) && e.id != player?.session?.episode?.id }
    func hides(_ t: PlayTarget) -> Bool { strict && t.unseen && !revealed.contains(t.episodeId ?? "") }
    /// Серия, какой её можно показать
    func safe(_ e: Episode) -> Episode { hides(e) ? e.bare : e }
    func reveal(_ e: Episode) { withAnimation(.easeOut(duration: 0.24)) { _ = revealed.insert(e.id) } }
}

extension View {
    /// Кадр угадывается, но ничего не выдаёт
    @ViewBuilder func veiled(_ on: Bool) -> some View {
        if on { blur(radius: 20 * Metrics.scale, opaque: true).brightness(-0.12).clipped() } else { self }
    }
}

/// Пункт меню серии
struct RevealButton: View {
    let episode: Episode
    @Environment(AppModel.self) private var app
    var body: some View {
        if app.hides(episode) { Button(L("Показать серию"), systemImage: "eye") { app.reveal(episode) } }
    }
}

#if !os(tvOS)
/// Глазок поверх размытого кадра
struct RevealEye: View {
    let episode: Episode
    @Environment(AppModel.self) private var app
    var body: some View {
        Button { app.reveal(episode) } label: {
            Image(systemName: "eye").font(.system(size: 17, weight: .medium)).foregroundStyle(.white)
                .frame(width: 44, height: 44).background(.black.opacity(0.45), in: .circle)
        }
        .buttonStyle(PlainPress()).accessibilityLabel(L("Показать серию \(episode.number)"))
    }
}
#endif

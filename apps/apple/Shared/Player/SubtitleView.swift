import SwiftUI

/// Реплики поверх кадра. Размер и место — от кадра 16:9, а не от экрана: на iPad в портрете и рядом с панелью
/// вокруг кадра много пустого места.
struct SubtitleView: View {
    let cues: [Cue]
    /// Высота видимого управления: реплики поднимаются над таймлайном, верхние опускаются под шапку
    var lift: CGFloat = 0
    var body: some View {
        GeometryReader { g in
            let h = min(g.size.height, g.size.width * 9 / 16)
            let edge = (g.size.height - h) / 2 + h * 0.07
            let size = min(max(13, h * 0.05), 64)
            ZStack {
                VStack(spacing: 4) { ForEach(Array(cues.filter(\.top).enumerated()), id: \.offset) { line($1, size * 0.82) } }
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top).padding(.top, lift > 0 ? max(72, edge) : edge)
                VStack(spacing: 4) { ForEach(Array(cues.filter { !$0.top }.enumerated()), id: \.offset) { line($1, size) } }
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
                    .padding(.bottom, max(lift, edge))
            }
            .frame(maxWidth: g.size.width * 0.86).frame(maxWidth: .infinity)
        }
        .animation(.easeOut(duration: 0.24), value: lift)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
    private func line(_ c: Cue, _ size: CGFloat) -> some View {
        c.runs.reduce(Text(verbatim: "")) { t, r in
            var x = Text(verbatim: r.text)
            if r.italic { x = x.italic() }
            if r.bold { x = x.bold() }
            return Text("\(t)\(x)")
        }
        .font(.custom("Onest-SemiBold", fixedSize: size)).foregroundStyle(.white).multilineTextAlignment(.center)
        .shadow(color: .black, radius: 1).shadow(color: .black, radius: 1.5).shadow(color: .black.opacity(0.7), radius: 5, y: 1)
    }
}

/// Кадр из спрайта над таймлайном.
struct PreviewFrame: View {
    let board: Storyboard
    let ms: Int
    let width: CGFloat
    @Environment(AppModel.self) private var app
    @State private var sheets: [Int: CGImage] = [:]
    var body: some View {
        let tile = Playback.tile(board, at: ms)
        // Пока раздача качается, каждый кадр — свой лист. Нужный в пути — виден сосед, но приглушённо
        let near = board.columns * board.rows == 1 ? tile.flatMap { t in (1...3).flatMap { [t.sheet - $0, t.sheet + $0] }.first { sheets[$0] != nil } } : nil
        let size = CGSize(width: width, height: width * CGFloat(board.height) / CGFloat(max(1, board.width)))
        ZStack {
            Color.ink2
            if let tile, sheets[tile.sheet] == nil, let near, let image = sheets[near] {
                Image(decorative: image, scale: 1).resizable().opacity(0.55)
            } else if let tile, let sheet = sheets[tile.sheet],
               let crop = sheet.cropping(to: CGRect(x: tile.column * board.width, y: tile.row * board.height, width: board.width, height: board.height)) {
                Image(decorative: crop, scale: 1).resizable()
            }
        }
        .frame(width: size.width, height: size.height)
        .clipShape(.rect(cornerRadius: 6))
        .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(.white.opacity(0.7), lineWidth: 1.5))
        // Показать нечего — остаётся только время: пустая рамка поверх видео хуже
        .opacity(near != nil || tile.map { sheets[$0.sheet] != nil } == true ? 1 : 0)
        .task(id: tile?.sheet) {
            // Полосу ведут быстро: спрашиваем только там, где задержались
            if board.columns * board.rows == 1 { try? await Task.sleep(for: .milliseconds(60)); if Task.isCancelled { return } }
            guard let n = tile?.sheet, sheets[n] == nil,
                  let url = app.api?.resolve(board.url.replacingOccurrences(of: "{n}", with: String(n))) else { return }
            if let i = await ImageStore.shared.image(url) { sheets[n] = i }
        }
    }
}

import SwiftUI

/// Оценки одной мелкой строкой: службы, в конце — друзья. Своя ставится кнопкой в ряду действий.
struct ScoreRow: View {
    let model: TitleModel
    let card: TitleCard

    /// Прежний сервер отдельных оценок не присылает: остаётся общая с карточки
    private var from: [ScoreFrom] {
        if let r = model.value?.rest.ratings, !r.isEmpty { return r }
        return card.rating.flatMap { $0 > 0 ? [ScoreFrom(source: "", name: L("рейтинг"), value: $0, max: 10)] : nil } ?? []
    }

    var body: some View {
        if !from.isEmpty || !model.friends.isEmpty {
            Wrap(spacing: 12 * Metrics.scale, line: 0) {
                ForEach(from, id: \.self) { cell(Score.text($0), $0.name).frame(minHeight: 28 * Metrics.scale) }
                TitleFriends(model: model)
            }
            .font(.onest(14, relativeTo: .subheadline))
        }
    }
    private func cell(_ value: String, _ name: String) -> some View {
        Text("\(Text(value).fontWeight(.semibold).foregroundStyle(Color.text1)) \(name)").foregroundStyle(Color.text2).monospacedDigit().lineLimit(1)
    }
}

/// «Досмотрели? Как вам?» — под кнопками страницы, когда титры прошли.
struct ScoreAsk: View {
    let model: TitleModel
    @Environment(AppModel.self) private var app
    @State private var asking = false
    var body: some View {
        // Без ZStack у пустого вида не сработал бы onChange
        ZStack { if asking { ask } }
            .onChange(of: [app.finished, model.value?.card.myStatus?.rawValue], initial: true) { askOnce() }
    }

    // MARK: После титров

    private var ask: some View {
        VStack(alignment: .leading, spacing: 6 * Metrics.scale) {
            HStack {
                Text(L("Досмотрели? Как вам?")).font(.onest(16, .semibold, relativeTo: .headline)).foregroundStyle(Color.text1)
                Spacer(minLength: 8)
                Button(L("Не сейчас")) { asking = false }.buttonStyle(TextButtonStyle())
            }
            ScoreScale(score: nil) { n in asking = false; Task { await model.setScore(app, n) } }
        }
        .frame(maxWidth: 480 * Metrics.scale)
    }
    /// Один раз на тайтл и только на его странице: поверх видео ничего не всплывает
    private func askOnce() {
        guard let c = model.value?.card, app.finished == c.id, c.kind != .series || c.myStatus == .completed else { return }
        app.finished = nil
        let key = "scoreAsked"
        let asked = UserDefaults.standard.stringArray(forKey: key) ?? []
        guard model.score == nil, model.liked == 0, !asked.contains(c.id) else { return }
        UserDefaults.standard.set(asked.suffix(199) + [c.id], forKey: key)
        asking = true
    }
}

/// Своя оценка. На телевизоре стоит в ряду кнопок: фокус по-прежнему начинается с просмотра.
struct ScoreButton: View {
    let model: TitleModel
    let title: String
    var compact = false
    @Environment(AppModel.self) private var app
    @State private var open = false

    var body: some View {
        Group {
            #if os(tvOS)
            Button { open = true } label: { HStack(spacing: 12) { Image(systemName: symbol); Text(model.score.map(String.init) ?? L("Оценить")).monospacedDigit() } }
                .buttonStyle(GhostButtonStyle())
                .fullScreenCover(isPresented: $open) { panel }
            #else
            RowAction(symbol: symbol, text: model.score.map { L("\($0) из\u{00A0}10") } ?? (model.liked > 0 ? L("Нравится") : model.liked < 0 ? L("Не\u{00A0}нравится") : L("Оценить")), on: model.score != nil || model.liked != 0, compact: compact) { open = true }
                // На телефоне система сама показывает его листом снизу
                .popover(isPresented: $open, arrowEdge: .bottom) { panel }
            #endif
        }
        .disabled(model.value == nil)
        .accessibilityLabel(model.score.map { L("Ваша оценка: \($0)") } ?? L("Оценить"))
    }
    private var symbol: String {
        if model.score != nil { return "star.fill" }
        return model.liked > 0 ? "hand.thumbsup.fill" : model.liked < 0 ? "hand.thumbsdown.fill" : "star"
    }

    private var panel: some View {
        ScorePanel(title: title, score: model.score, said: model.score != nil || model.liked != 0) { n in
            open = false
            Task { await model.setScore(app, n) }
        }
    }
}

/// Окошко с выбором: лист на телефоне, у кнопки на iPad и Mac, во весь экран на телевизоре.
private struct ScorePanel: View {
    let title: String
    let score: Int?
    let said: Bool
    let pick: (Int?) -> Void
    var body: some View {
        VStack(alignment: .leading, spacing: 12 * Metrics.scale) {
            Text(title).font(.onest(13, .semibold, relativeTo: .footnote)).foregroundStyle(Color.text3).lineLimit(1)
            ScoreScale(score: score, keys: true) { pick($0) }
            if said { Button(L("Убрать оценку"), systemImage: "xmark") { pick(nil) }.buttonStyle(TextButtonStyle()) }
        }
        #if os(tvOS)
        .frame(width: 1200).frame(maxWidth: .infinity, maxHeight: .infinity).background(Color.ink1.ignoresSafeArea())
        #else
        .padding(20)
        .frame(minWidth: 320, idealWidth: 480)
        .presentationDetents([.height(said ? 280 : 236)]).presentationDragIndicator(.visible)
        // У окошка на Vision Pro подложка своя — стекло
        #if !os(visionOS)
        .presentationBackground(Color.ink1)
        #endif
        #endif
    }
}

/// Шкала 1…10: одно касание — оценка.
struct ScoreScale: View {
    let score: Int?
    /// Цифры с клавиатуры, ноль — десять: только пока открыто окошко
    var keys = false
    let pick: (Int) -> Void
    @State private var over: Int?
    #if os(tvOS)
    @FocusState private var focused: Int?
    private var shown: Int? { focused ?? score }
    private let narrow = false
    #else
    private var shown: Int? { over ?? score }
    #if os(iOS) || os(visionOS)
    @Environment(\.horizontalSizeClass) private var width
    private var narrow: Bool { width == .compact }
    #else
    private let narrow = false
    #endif
    #endif

    var body: some View {
        VStack(alignment: .leading, spacing: 8 * Metrics.scale) {
            HStack(alignment: .firstTextBaseline, spacing: 8 * Metrics.scale) {
                if let n = shown { Text("\(n)").font(.onest(24, .semibold, relativeTo: .title2)).monospacedDigit().foregroundStyle(Color.text1) }
                Text(shown.map(Score.word) ?? L("Выберите от\u{00A0}1 до\u{00A0}10")).font(.onest(15, relativeTo: .subheadline)).foregroundStyle(Color.text2)
            }
            .frame(minHeight: 32 * Metrics.scale).accessibilityHidden(true)
            // Десять в ряд узки для пальца: на телефоне две строки по пять
            Grid(horizontalSpacing: gap, verticalSpacing: gap) {
                if narrow { row(1...5); row(6...10) } else { row(Score.all) }
            }
        }
        #if os(tvOS)
        .defaultFocus($focused, score ?? 7)
        .focusSection()
        #endif
    }
    private var gap: CGFloat { narrow ? 6 : 4 * Metrics.scale }
    private func row(_ r: ClosedRange<Int>) -> some View { GridRow { ForEach(r, id: \.self) { one($0) } } }

    @ViewBuilder private func one(_ n: Int) -> some View {
        let b = Button { pick(n) } label: {
            Text("\(n)").font(.onest(narrow ? 18 : 15, .semibold, relativeTo: .headline)).monospacedDigit()
                .foregroundStyle(n == shown ? Color.onAmber : (shown ?? 0) > n ? .text1 : .text2)
                .frame(maxWidth: .infinity, minHeight: (narrow ? 52 : 44) * Metrics.scale)
                .background(n == shown ? Color.amber : (shown ?? 0) > n ? .fill3 : .fill2, in: .rect(cornerRadius: 8 * Metrics.scale))
                .contentShape(.rect)
        }
        .buttonStyle(ScorePress())
        .accessibilityLabel("\(n), \(Score.word(n))").accessibilityAddTraits(n == score ? .isSelected : [])
        #if os(tvOS)
        b.focused($focused, equals: n)
        #else
        if keys { b.onHover { over = $0 ? n : nil }.keyboardShortcut(KeyEquivalent(n == 10 ? "0" : Character("\(n)")), modifiers: []) } else { b.onHover { over = $0 ? n : nil } }
        #endif
    }
}

private struct ScorePress: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { configuration.label.opacity(configuration.isPressed ? 0.7 : 1) }
}

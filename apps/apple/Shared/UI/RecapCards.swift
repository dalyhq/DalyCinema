import CoreText
import SwiftUI
import UniformTypeIdentifiers

/// Сколько места у рассказа и какие в нём размеры.
struct RecapStage: Equatable {
    let size: CGSize
    init(_ size: CGSize) { self.size = size }

    static let tv = Metrics.scale > 1
    /// Над полосками: на Mac там кнопки окна
    static var top: CGFloat {
        #if os(macOS)
        44
        #elseif os(tvOS)
        0
        #else
        8
        #endif
    }
    /// Полоски и крестик под ними
    static var head: CGFloat { top + (tv ? 40 : 52) }
    var bottom: CGFloat { Self.tv ? 20 : wide ? 32 : 20 }
    var wide: Bool { size.width >= 600 }
    /// Телефон на боку: в столбик сюда почти ничего не встаёт
    var low: Bool { wide && size.height < 480 }
    var room: CGSize { CGSize(width: size.width - Metrics.pad * 2, height: max(0, size.height - Self.head - bottom)) }
    /// Строка во всю ширину iPad и телевизора не читается
    var column: CGFloat { wide ? min(room.width * 0.72, 900 * Metrics.scale) : room.width }
    /// Кегль: телефон, iPad и Mac, телевизор
    func pick(_ phone: CGFloat, _ wide: CGFloat, _ tv: CGFloat) -> CGFloat { Self.tv ? tv * Metrics.scale : self.wide ? wide : phone }
}

/// Крупное — целиком: кегль меньше, пока самое длинное слово не встанет в строку, а всё вместе — в отведённую высоту.
/// Строки набираются по одной: свой интервал у Onest рассчитан на текст, а в заголовке они расползались бы.
struct RecapHeadline: View {
    private struct Line { var text: String; var lead: CGFloat }
    private let lines: [Line]
    private let size: CGFloat
    private let text: String
    /// Число набегает от нуля
    var counted = false

    /// Шаг строк в долях кегля
    private static let step = 1.06

    init(_ text: String, base: CGFloat, width: CGFloat, height: CGFloat, counted: Bool = false) {
        var size = base, lines = Self.split(text, size, width)
        while size > 18, lines == nil || CGFloat(lines!.count) * size * Self.step > height {
            size *= 0.94
            lines = Self.split(text, size, width)
        }
        (self.text, self.size, self.lines, self.counted) = (text, size, lines ?? [Line(text: text, lead: 0)], counted)
    }

    /// nil — какое-то слово шире строки
    private static func split(_ text: String, _ size: CGFloat, _ width: CGFloat) -> [Line]? {
        let font = CTFontCreateWithName("Onest-Bold" as CFString, size, nil)
        let all = NSAttributedString(string: text, attributes: [NSAttributedString.Key(kCTFontAttributeName as String): font])
        let setter = CTTypesetterCreateWithAttributedString(all)
        var out: [Line] = [], at = 0
        while at < all.length {
            let n = CTTypesetterSuggestLineBreak(setter, at, width)
            // Разрез посреди слова: CoreText рвёт его, только когда иначе никак
            guard n > 0, at + n == all.length || (all.string as NSString).substring(with: NSRange(location: at + n - 1, length: 1)).first.map({ $0.isWhitespace || "-–—".contains($0) }) == true else { return nil }
            // У каждой буквы своё поле слева: крупные строки равняются по самим буквам
            let lead = CTLineGetBoundsWithOptions(CTTypesetterCreateLine(setter, CFRange(location: at, length: n)), .useGlyphPathBounds).minX
            out.append(Line(text: (all.string as NSString).substring(with: NSRange(location: at, length: n)).trimmingCharacters(in: .whitespaces), lead: lead))
            at += n
        }
        return out
    }

    var body: some View {
        let font = Font.custom("Onest-Bold", fixedSize: size)
        VStack(alignment: .leading, spacing: 0) {
            ForEach(lines.indices, id: \.self) { i in
                Group { if counted, lines.count == 1 { RollingText(text: lines[i].text, font: font) } else { Text(lines[i].text).font(font) } }
                    .tracking(-size / 32).lineLimit(1).fixedSize().frame(height: size * Self.step).padding(.leading, -lines[i].lead)
            }
        }
        .accessibilityElement(children: .ignore).accessibilityLabel(text).accessibilityAddTraits(.isHeader)
    }
}

/// Мягкое появление по очереди; с «Уменьшением движения» всё сразу на месте.
private struct Rise: ViewModifier {
    let turn: Int
    @Environment(\.accessibilityReduceMotion) private var calm
    @State private var here = false
    func body(content: Content) -> some View {
        content.opacity(here || calm ? 1 : 0).offset(y: here || calm ? 0 : 14)
            .onAppear { withAnimation(.easeOut(duration: 0.5).delay(0.08 * Double(turn))) { here = true } }
    }
}
private extension View { func rise(_ turn: Int) -> some View { modifier(Rise(turn: turn)) } }

/// Число набегает от нуля; место под ним сразу по итогу, поэтому вокруг ничего не двигается.
private struct RollingText: View {
    let text: String
    let font: Font
    var bare = false
    @Environment(\.accessibilityReduceMotion) private var calm
    @State private var part = 0.0
    var body: some View {
        if calm || !RecapCount.counts(text, bare: bare) { Text(text).font(font) } else {
            Text(text).font(font).hidden()
                .overlay(alignment: .topLeading) { Step(text: text, font: font, part: part).fixedSize() }
                .onAppear { withAnimation(.easeOut(duration: 1.1).delay(0.1)) { part = 1 } }
                .accessibilityElement(children: .ignore).accessibilityLabel(text).accessibilityAddTraits(.isStaticText)
        }
    }
    private struct Step: View, @preconcurrency Animatable {
        let text: String
        let font: Font
        var part: Double
        var animatableData: Double { get { part } set { part = newValue } }
        var body: some View { Text(RecapCount.at(text, part)).font(font) }
    }
}

// MARK: Карточка

struct RecapCardView<Finish: View>: View {
    let card: RecapCard
    let stage: RecapStage
    var reading: AccessibilityFocusState<Bool>.Binding
    /// Кнопки последней карточки
    @ViewBuilder let finish: Finish

    var body: some View {
        // Прокрутки в рассказе нет: не помещается — всё мельче
        ViewThatFits(in: .vertical) { page(1); page(0.88); page(0.76); page(0.64); page(0.54) }
            .frame(width: stage.room.width, height: stage.room.height, alignment: .bottomLeading)
            .padding(.top, RecapStage.head).padding(.bottom, stage.bottom).padding(.horizontal, Metrics.pad)
            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
            .foregroundStyle(Color.text1)
    }

    @ViewBuilder private func page(_ k: CGFloat) -> some View {
        switch card.look {
        case .cover: head(k, stage.pick(116, 190, 124), share: 0.6)
        case .fact:
            VStack(alignment: .leading, spacing: 28 * k * Metrics.scale) {
                head(k, RecapCount.counts(card.value ?? "") ? stage.pick(84, 140, 100) : stage.pick(58, 96, 70), share: 0.5)
                if !card.facts.isEmpty { facts(k).rise(2) }
            }
        case .list where stage.low: aside(head(k, 52, share: 0.6, width: stage.room.width * 0.42), lines(k))
        case .list:
            VStack(alignment: .leading, spacing: 24 * k * Metrics.scale) {
                head(k, stage.pick(38, 56, 42), share: 0.25)
                if stage.wide { posters(k) } else { rows(k) }
            }
        case .bars:
            if stage.low { aside(head(k, 72, share: 0.5, width: stage.room.width * 0.42), bars(k)) } else {
                VStack(alignment: .leading, spacing: 28 * k * Metrics.scale) {
                    head(k, stage.pick(52, 88, 64), share: 0.4)
                    bars(k).frame(width: min(stage.room.width, 560 * Metrics.scale))
                }
            }
        case .finale: finale(k)
        }
    }

    private func aside(_ head: some View, _ rest: some View) -> some View { HStack(alignment: .bottom, spacing: 32) { head; rest } }

    /// Мелко — о чём речь, крупно — ответ, под ним — подробность
    private func head(_ k: CGFloat, _ base: CGFloat, share: CGFloat, width: CGFloat? = nil) -> some View {
        let width = width ?? stage.column
        return VStack(alignment: .leading, spacing: 8 * k * Metrics.scale) {
            if let t = card.top { Text(t).font(.onest(16 * k, .medium)).foregroundStyle(Color.text2).rise(0) }
            if let v = card.value {
                RecapHeadline(v, base: base * k, width: width, height: stage.room.height * share, counted: true).accessibilityFocused(reading).rise(1)
            }
            if let t = card.text { Text(t).font(.onest(18 * k, relativeTo: .headline)).foregroundStyle(Color.text2).rise(2) }
        }
        .fixedSize(horizontal: false, vertical: true)
        .frame(width: width, alignment: .leading)
    }

    private func facts(_ k: CGFloat) -> some View {
        let all = ForEach(card.facts.indices, id: \.self) { i in RecapFact(fact: card.facts[i], size: 28 * k, name: 14 * k, counted: true) }
        return ViewThatFits(in: .horizontal) {
            HStack(alignment: .top, spacing: 32 * k * Metrics.scale) { all }.fixedSize()
            VStack(alignment: .leading, spacing: 14 * k) { all }
        }
    }

    private func bars(_ k: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 16 * k * Metrics.scale) {
            ForEach(card.bars.indices, id: \.self) { i in RecapBar(bar: card.bars[i], turn: i, k: k).rise(i + 2) }
        }
    }

    // MARK: Тайтлы

    private func rows(_ k: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 12 * k) {
            ForEach(card.items.indices, id: \.self) { i in
                let x = card.items[i]
                HStack(spacing: 14) {
                    RemoteImage(path: x.poster, width: 60).frame(width: 60 * k, height: 90 * k).clipShape(.rect(cornerRadius: Metrics.radius))
                    named(x, k)
                }
                .accessibilityElement(children: .combine).rise(i + 2)
            }
        }
        .frame(width: stage.column, alignment: .leading)
    }
    /// То же для телефона на боку: время — справа от названия, иначе пять строк не встают
    private func lines(_ k: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 8 * k) {
            ForEach(card.items.indices, id: \.self) { i in
                let x = card.items[i]
                HStack(spacing: 12) {
                    RemoteImage(path: x.poster, width: 32).frame(width: 32 * k, height: 48 * k).clipShape(.rect(cornerRadius: 4))
                    Text(x.title).font(.onest(15 * k, .semibold)).fixedSize(horizontal: false, vertical: true).frame(maxWidth: .infinity, alignment: .leading)
                    if let n = x.note, !n.isEmpty { Text(n).font(.onest(14 * k, relativeTo: .subheadline)).foregroundStyle(Color.text2).fixedSize() }
                }
                .accessibilityElement(children: .combine).rise(i + 2)
            }
        }
    }
    private func posters(_ k: CGFloat) -> some View {
        let gap = Metrics.gap * 1.6, n = CGFloat(max(5, card.items.count))
        let w = min((stage.room.width - gap * (n - 1)) / n, stage.room.height * 0.52 / 1.5, 220 * Metrics.scale) * k
        return HStack(alignment: .top, spacing: gap) {
            ForEach(card.items.indices, id: \.self) { i in
                VStack(alignment: .leading, spacing: 10 * Metrics.scale * k) {
                    RemoteImage(path: card.items[i].poster, width: w).frame(width: w, height: w * 1.5).clipShape(.rect(cornerRadius: Metrics.radius))
                    named(card.items[i], k)
                }
                .frame(width: w, alignment: .leading).accessibilityElement(children: .combine).rise(i + 2)
            }
        }
    }
    private func named(_ x: RecapCard.Item, _ k: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(x.title).font(.onest(16 * k, .semibold))
            if let n = x.note, !n.isEmpty { Text(n).font(.onest(14 * k, relativeTo: .subheadline)).foregroundStyle(Color.text2) }
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    // MARK: Финал

    @ViewBuilder private func finale(_ k: CGFloat) -> some View {
        let base = stage.pick(48, 76, 58)
        if stage.wide {
            let gap = (stage.low ? 32 : 56) * Metrics.scale
            // Постеры — сколько позволит высота, но не больше половины ширины
            let side = card.items.isEmpty ? 0 : min(stage.room.width * (stage.low ? 0.4 : 0.48), RecapMosaic<EmptyView>.width(card.items.count, height: stage.room.height * 0.94))
            HStack(alignment: .bottom, spacing: gap) {
                VStack(alignment: .leading, spacing: 28 * k * Metrics.scale) {
                    head(k, base, share: 0.4, width: stage.room.width - side - gap)
                    RecapFacts(facts: card.facts, size: 20 * k, name: 14 * k).rise(3)
                    finish.rise(4)
                }
                .frame(width: stage.room.width - side - gap, alignment: .leading)
                mosaic(side)
            }
        } else {
            VStack(alignment: .leading, spacing: 22 * k) {
                head(k, base, share: 0.2)
                mosaic(stage.room.width * (k == 1 ? 1 : k * 0.94))
                RecapFacts(facts: card.facts, size: 18 * k, name: 13 * k).rise(3)
                finish.rise(4)
            }
            .frame(width: stage.room.width, alignment: .leading)
        }
    }
    @ViewBuilder private func mosaic(_ width: CGFloat) -> some View {
        if !card.items.isEmpty {
            RecapMosaic(count: card.items.count, width: width) { i, w in
                RemoteImage(path: card.items[i].poster, width: w).frame(width: w, height: w * 1.5).clipShape(.rect(cornerRadius: Metrics.radius))
            }
            .accessibilityElement(children: .ignore).accessibilityLabel(card.items.map(\.title).joined(separator: ", ")).rise(2)
        }
    }
}

/// Главный постер крупно, остальные рядом по два: ни один не обрезан. Два и четыре — ровным рядом.
struct RecapMosaic<Cell: View>: View {
    let count: Int
    let width: CGFloat
    @ViewBuilder let cell: (Int, CGFloat) -> Cell
    private var gap: CGFloat { width / 44 }

    /// Ширина, при которой мозаика не выше заданного
    static func width(_ count: Int, height: CGFloat) -> CGFloat { height * (count == 5 ? 1.375 : count == 3 ? 1.015 : 0.667 * CGFloat(count)) }

    var body: some View {
        if count == 5 || count == 3 {
            // Высота большого — две малых и зазор между ними
            let columns = CGFloat(count / 2), s = (width - gap * (columns + 2 / 3)) / (columns + 2)
            HStack(alignment: .top, spacing: gap) {
                cell(0, 2 * s + gap * 2 / 3)
                ForEach(Array(stride(from: 1, to: count, by: 2)), id: \.self) { i in VStack(spacing: gap) { cell(i, s); cell(i + 1, s) } }
            }
        } else {
            let n = CGFloat(count), w = min((width - gap * (n - 1)) / n, width * 0.6)
            HStack(spacing: gap) { ForEach(0..<count, id: \.self) { cell($0, w) } }
        }
    }
}

struct RecapFact: View {
    let fact: RecapCard.Fact
    let size: CGFloat
    let name: CGFloat
    /// Число набегает
    var counted = false
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Group { if counted { RollingText(text: fact.value, font: .onest(size, .semibold), bare: true) } else { Text(fact.value).font(.onest(size, .semibold)) } }.foregroundStyle(Color.text1)
            Text(fact.name).font(.onest(name, relativeTo: .footnote)).foregroundStyle(Color.text3)
        }
        .fixedSize(horizontal: false, vertical: true).accessibilityElement(children: .combine)
    }
}

/// Факты в два столбца.
struct RecapFacts: View {
    let facts: [RecapCard.Fact]
    let size: CGFloat
    let name: CGFloat
    var body: some View {
        Grid(alignment: .topLeading, horizontalSpacing: size * Metrics.scale, verticalSpacing: size * 0.8 * Metrics.scale) {
            ForEach(Array(stride(from: 0, to: facts.count, by: 2)), id: \.self) { i in
                GridRow {
                    ForEach([i, i + 1], id: \.self) { n in
                        if facts.indices.contains(n) { RecapFact(fact: facts[n], size: size, name: name).frame(maxWidth: .infinity, alignment: .leading) } else { Color.clear.frame(height: 0) }
                    }
                }
            }
        }
    }
}

/// Доля: самая длинная — светлая, остальные тише.
private struct RecapBar: View {
    let bar: RecapCard.Bar
    let turn: Int
    let k: CGFloat
    @Environment(\.accessibilityReduceMotion) private var calm
    @State private var grown = false
    var body: some View {
        let share = min(1, max(0, bar.share))
        VStack(spacing: 7 * k * Metrics.scale) {
            HStack(alignment: .firstTextBaseline) {
                Text(bar.name).foregroundStyle(Color.text1)
                Spacer(minLength: 12)
                Text(bar.note).foregroundStyle(Color.text2)
            }
            .font(.onest(16 * k, .medium)).fixedSize(horizontal: false, vertical: true)
            Capsule().fill(Color.fill2).frame(height: 5 * Metrics.scale)
                .overlay(alignment: .leading) {
                    GeometryReader { g in Capsule().fill(share >= 1 ? Color.text1 : .text4).frame(width: grown || calm ? g.size.width * share : 0) }
                }
        }
        .onAppear { withAnimation(.easeOut(duration: 0.8).delay(0.15 + 0.08 * Double(turn))) { grown = true } }
        .accessibilityElement(children: .combine)
    }
}

// MARK: Вопрос

/// Сначала угадать: вопрос и варианты. После выбора видно, верно ли, и открывается сама карточка.
struct RecapQuestion: View {
    let guess: RecapCard.Guess
    let choice: Int?
    let stage: RecapStage
    let verdict: (Bool) -> String
    var reading: AccessibilityFocusState<Bool>.Binding
    let pick: (Int) -> Void
    #if os(tvOS)
    @FocusState private var on: Int?
    #endif

    var body: some View {
        ViewThatFits(in: .vertical) { page(1); page(0.86); page(0.72) }
            .frame(width: stage.room.width, height: stage.room.height, alignment: .bottomLeading)
            .padding(.top, RecapStage.head).padding(.bottom, stage.bottom).padding(.horizontal, Metrics.pad)
            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
            .animation(.easeOut(duration: 0.24), value: choice)
            #if os(tvOS)
            .onAppear { on = 0 }
            #endif
    }

    private func page(_ k: CGFloat) -> some View {
        let width = stage.low ? stage.room.width * 0.48 : stage.column
        let line = { RecapHeadline($0, base: stage.low ? 44 * k : stage.pick(40, 64, 46) * k, width: width, height: stage.room.height * (stage.low ? 0.9 : 0.45)) }
        let split = stage.low ? AnyLayout(HStackLayout(alignment: .bottom, spacing: 32)) : AnyLayout(VStackLayout(alignment: .leading, spacing: 28 * k * Metrics.scale))
        return split {
            // Ответ встаёт на место вопроса: ничего не прыгает
            ZStack(alignment: .bottomLeading) {
                line(guess.question).opacity(choice == nil ? 1 : 0).accessibilityFocused(reading).accessibilityHidden(choice != nil)
                if let choice { line(verdict(choice == guess.answer)).transition(.opacity) }
            }
            .foregroundStyle(Color.text1).frame(width: width, alignment: .leading).rise(0)
            VStack(spacing: 10 * Metrics.scale) {
                ForEach(guess.options.indices, id: \.self) { i in
                    Button { pick(i) } label: { Text(guess.options[i]) }
                        .buttonStyle(Option(state: choice == nil ? .open : i == guess.answer ? .right : i == choice ? .wrong : .rest, k: k))
                        #if os(tvOS)
                        .focused($on, equals: i)
                        #endif
                        .rise(i + 1)
                }
            }
            .frame(width: stage.low ? nil : min(stage.room.width, 560 * Metrics.scale))
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    private struct Option: ButtonStyle {
        enum Mark { case open, right, wrong, rest }
        let state: Mark
        let k: CGFloat
        func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration, state: state, k: k) }
        private struct Face: View {
            let configuration: Configuration
            let state: Mark
            let k: CGFloat
            @Environment(\.isFocused) private var focused
            @State private var hover = false
            var body: some View {
                let lit = state == .right || state == .open && focused && RecapStage.tv
                HStack(spacing: 12 * Metrics.scale) {
                    configuration.label.multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 0)
                    if state == .right || state == .wrong { Image(systemName: state == .right ? "checkmark" : "xmark").imageScale(.small).transition(.opacity) }
                }
                .font(.onest(17 * k, .semibold))
                .foregroundStyle(lit ? Color.black : state == .open ? .text1 : .text3)
                .padding(.horizontal, 20 * Metrics.scale).padding(.vertical, 12 * k * Metrics.scale)
                .frame(minHeight: max(44, 58 * k) * (RecapStage.tv ? 1.4 : 1))
                .background(lit ? Color.text1 : state == .open ? (hover ? .fill3 : .fill2) : .fill1, in: .rect(cornerRadius: 12 * Metrics.scale))
                .contentShape(.rect(cornerRadius: 12 * Metrics.scale))
                .tvFocus(focused && state == .open, pressed: configuration.isPressed)
                #if !os(tvOS)
                .onHover { hover = $0 }
                #endif
            }
        }
    }
}

// MARK: Картинка, которой делятся

#if !os(tvOS)
/// Вертикальная картинка 1080 × 1920: под истории и переписку.
struct RecapPicture: Transferable, Sendable {
    let title: String
    let png: Data
    let frame: CGImage
    var image: Image { Image(decorative: frame, scale: 1) }

    static var transferRepresentation: some TransferRepresentation {
        DataRepresentation(exportedContentType: .png) { $0.png }.suggestedFileName { "\($0.title).png" }
    }

    /// Рисуется разом, поэтому постеры загружаются до этого
    @MainActor static func make(_ card: RecapCard, _ api: APIClient?) async -> RecapPicture? {
        var posters: [CGImage?] = []
        for i in card.items.prefix(3) {
            let url = api?.image(i.poster, width: 640)
            if let url { posters.append(await ImageStore.shared.image(url)) } else { posters.append(nil) }
        }
        let r = ImageRenderer(content: RecapPoster(card: card, posters: posters).environment(\.colorScheme, .dark).environment(\.dynamicTypeSize, .large))
        (r.scale, r.isOpaque) = (1, true)
        guard let frame = r.cgImage else { return nil }
        let out = NSMutableData()
        guard let file = CGImageDestinationCreateWithData(out, UTType.png.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(file, frame, nil)
        guard CGImageDestinationFinalize(file) else { return nil }
        return RecapPicture(title: ["DalyCinema", card.value].compactMap(\.self).joined(separator: " — "), png: out as Data, frame: frame)
    }
}

/// Раскладка — как у сайта (`utils/recap.ts`): итог, главный постер и два рядом, факты, знак.
private struct RecapPoster: View {
    let card: RecapCard
    let posters: [CGImage?]
    private let width: CGFloat = 904
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let t = card.top { Text(t).font(.onest(36, .medium)).foregroundStyle(Color.text3).padding(.bottom, 16) }
            if let v = card.value { RecapHeadline(v, base: 150, width: width, height: 330).foregroundStyle(Color.text1).padding(.bottom, 52) }
            if !posters.isEmpty {
                RecapMosaic(count: min(3, posters.count), width: width) { i, w in
                    Group { if let p = posters[i] { Image(decorative: p, scale: 1).resizable().scaledToFill() } else { Color.ink3.overlay(Glyph().fill(Color.fill2).frame(width: w / 3, height: w / 3)) } }
                        .frame(width: w, height: w * 1.5).clipShape(.rect(cornerRadius: 14))
                }
                .padding(.bottom, 64)
            }
            RecapFacts(facts: card.facts, size: 44, name: 30)
            Spacer(minLength: 32)
            Logo(size: 38)
        }
        .padding(.horizontal, 88).padding(.top, 120).padding(.bottom, 90)
        .frame(width: 1080, height: 1920, alignment: .topLeading)
        .background(Color.black)
    }
}
#endif

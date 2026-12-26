import SwiftUI

/// Разговор комнаты: лента, быстрые реакции и поле. Занимает всё место, что дали.
struct ChatView: View {
    let together: Together
    @State private var asked: Complaint?
    #if !os(tvOS)
    @FocusState private var typing: Bool
    @Environment(AppModel.self) private var app
    #endif

    var body: some View {
        VStack(spacing: 10 * Metrics.scale) {
            #if !os(tvOS)
            if together.trayOpen { StickerTray(together: together) } else { log }
            #endif
            reactions
            #if !os(tvOS)
            field
            #endif
        }
        .complaints($asked) { together.drop($0) }
        .onAppear { together.reading = true }
        .onDisappear { together.reading = false; together.typing = false; together.trayOpen = false }
    }

    private var reactions: some View {
        HStack(spacing: Metrics.scale > 1 ? 20 : 0) {
            ForEach(RoomLine.faces, id: \.self) { e in
                Button { together.react(e) } label: { Text(e).font(.system(size: 24 * Metrics.scale)).frame(maxWidth: Metrics.scale > 1 ? nil : .infinity, minHeight: 44) }
                    #if os(tvOS)
                    .buttonStyle(GhostButtonStyle(compact: true))
                    #else
                    .buttonStyle(PlainPress())
                    #endif
                    .accessibilityLabel(L("Ответить: \(e)"))
            }
            #if !os(tvOS)
            Button { typing = false; together.trayOpen.toggle() } label: { Image(systemName: "theatermasks").font(.system(size: 19, weight: .medium)).frame(maxWidth: .infinity, minHeight: 44) }
                .buttonStyle(PlainPress()).foregroundStyle(together.trayOpen ? Color.amber : .text1).accessibilityLabel(L("Стикеры")).help(L("Стикеры"))
            #endif
        }
        .disabled(!together.linked)
        #if os(tvOS)
        .focusSection()
        #endif
    }

    #if !os(tvOS)
    private var log: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                let list = together.chat
                ForEach(Array(list.enumerated()), id: \.element.id) { n, m in line(m, first: RoomLine.starts(list, n), top: n == 0) }
            }
            .padding(.vertical, 6)
        }
        // Новое прокручивает вниз, только если человек не листает назад
        .defaultScrollAnchor(.bottom)
        .scrollIndicators(.hidden)
        .overlay {
            if together.chat.isEmpty { Text(L("Здесь можно переписываться, не\u{00A0}выходя из\u{00A0}фильма")).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text3).multilineTextAlignment(.center).padding(.horizontal, 24) }
        }
        #if os(iOS)
        .scrollDismissesKeyboard(.interactively)
        #endif
        .accessibilityLabel(L("Чат"))
    }
    private func line(_ m: RoomLine, first: Bool, top: Bool) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            if first {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(together.isMine(m) ? L("Вы") : m.name).font(.onest(13, .semibold, relativeTo: .footnote)).foregroundStyle(Color.text2)
                    Text(m.at, format: .dateTime.hour().minute()).font(.onest(12, relativeTo: .caption)).monospacedDigit().foregroundStyle(Color.text3)
                }
            }
            Text(m.text).font(.onest(15)).foregroundStyle(Color.text1)
        }
        .frame(maxWidth: .infinity, alignment: .leading).padding(.top, first && !top ? 14 : 3).contentShape(.rect)
        .accessibilityElement(children: .combine)
        .lineMenu(app.me?.safety == true && !together.isMine(m)) {
            Button(L("Скопировать"), systemImage: "doc.on.doc") { copy(m.text) }
            ComplaintItems(about: Complaint(userId: m.by, name: m.name, roomId: together.id, text: m.text), asked: $asked)
        }
    }

    private func copy(_ text: String) {
        #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #else
        UIPasteboard.general.string = text
        #endif
    }

    private var field: some View {
        @Bindable var t = together
        return HStack(spacing: 4) {
            TextField(L("Сообщение"), text: $t.draft)
                .textFieldStyle(.plain).font(.onest(16)).foregroundStyle(Color.text1).focused($typing)
                .padding(.horizontal, 14).frame(minHeight: 46).background(Color.fill1, in: .rect(cornerRadius: 10))
                .submitLabel(.send)
                // Отправили — пишем дальше, клавиатура остаётся
                .onSubmit { together.write(); typing = true }
                .onChange(of: t.draft) { if $1.count > RoomLine.maxText { t.draft = String($1.prefix(RoomLine.maxText)) } }
                .onChange(of: typing) { together.typing = $1 }
                #if os(macOS)
                .onExitCommand { typing = false }
                #endif
            Button { together.write() } label: { Image(systemName: "arrow.up.circle.fill").font(.system(size: 28)).frame(width: 44, height: 44) }
                .buttonStyle(PlainPress()).foregroundStyle(empty ? Color.text4 : .text1).disabled(empty || !t.linked).accessibilityLabel(L("Отправить"))
        }
    }
    private var empty: Bool { together.draft.allSatisfy(\.isWhitespace) }
    #endif
}

/// Поверх видео: новые сообщения и реакции на несколько секунд.
struct ChatOver: View {
    let together: Together
    /// Лента рядом: поверх нужны только реакции
    var facesOnly = false
    @Environment(AppModel.self) private var app
    private var lines: Bool { !facesOnly && (app.settings?.together?.chatOver ?? true) }
    @Environment(\.accessibilityReduceMotion) private var calm
    var body: some View {
        let s = Metrics.scale
        ZStack {
            VStack(alignment: .trailing, spacing: 6 * s) {
                if lines {
                    ForEach(together.latest) { m in
                        (Text(m.name + "  ").foregroundStyle(Color.text2).fontWeight(.semibold) + Text(m.text).foregroundStyle(Color.text1))
                            .font(.onestFixed(14)).lineLimit(3)
                            .padding(.horizontal, 12 * s).padding(.vertical, 8 * s).background(.black.opacity(0.74), in: .rect(cornerRadius: 10 * s))
                            .transition(.opacity)
                    }
                }
            }
            .frame(maxWidth: 340 * s, maxHeight: .infinity, alignment: .topTrailing).frame(maxWidth: .infinity, alignment: .trailing)
            ZStack(alignment: .bottomTrailing) {
                ForEach(together.faces) { f in FlyingFace(face: f, calm: calm).padding(.trailing, CGFloat(f.id % 4) * 34 * s) }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing).accessibilityHidden(true)
        }
        .animation(.easeOut(duration: 0.3), value: together.latest)
        .allowsHitTesting(false)
    }
}
private struct FlyingFace: View {
    let face: Together.Face
    let calm: Bool
    @State private var up = false
    @State private var gone = false
    var body: some View {
        VStack(spacing: 2) {
            Text(face.emoji).font(.system(size: 30 * Metrics.scale))
            Text(face.name).font(.onestFixed(11)).foregroundStyle(Color.text1).shadow(color: .black, radius: 3).lineLimit(1)
        }
        .fixedSize()
        .offset(y: up && !calm ? -120 * Metrics.scale : 0).opacity(gone ? 0 : 1)
        .onAppear {
            withAnimation(.easeOut(duration: 2.5)) { up = true }
            withAnimation(.easeIn(duration: 0.7).delay(1.8)) { gone = true }
        }
    }
}

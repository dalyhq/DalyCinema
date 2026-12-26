import SwiftUI

/// Окно с одним делом поверх экрана: лист на телефоне и Mac, весь экран на телевизоре.
struct Panel<Content: View>: View {
    let title: String
    var tall = true
    /// Читают целиком: на телефоне лист сразу раскрыт
    var full = false
    @ViewBuilder let content: Content
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        #if os(tvOS)
        ScrollView {
            VStack(alignment: .leading, spacing: 32) {
                Text(title).font(.onest(28, .bold)).foregroundStyle(Color.text1)
                content
            }
            .frame(maxWidth: 1300, alignment: .leading).padding(80).frame(maxWidth: .infinity)
        }
        .background(Color.ink1.ignoresSafeArea())
        #else
        ScrollView { content.frame(maxWidth: .infinity, alignment: .leading).padding(20) }
            .sheetFrame(title) { dismiss() }
        #if os(macOS)
            .frame(width: tall ? 560 : 460, height: tall ? 640 : 440)
        #else
            .presentationDetents(full ? [.large] : [.medium, .large])
        #endif
        #endif
    }
}

#if !os(tvOS)
extension View {
    /// Шапка окна: название и крестик справа — одна на все окна.
    func sheetFrame(_ title: String, close: @escaping () -> Void) -> some View {
        #if os(macOS)
        VStack(spacing: 0) {
            HStack {
                Text(title).font(.onest(17, .semibold)).foregroundStyle(Color.text1).lineLimit(1).accessibilityAddTraits(.isHeader)
                Spacer()
                Button(action: close) { Image(systemName: "xmark").font(.system(size: 13, weight: .semibold)).foregroundStyle(Color.text2).frame(width: 32, height: 32).contentShape(.rect) }
                    .buttonStyle(PlainPress()).keyboardShortcut(.cancelAction).accessibilityLabel(L("Закрыть"))
            }
            .padding(.leading, 20).padding(.trailing, 12).padding(.top, 14).padding(.bottom, 2)
            self
        }
        .background(Color.ink1).tint(.amber)
        #else
        NavigationStack {
            background(Color.ink1)
                .navigationTitle(title).navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .topBarTrailing) { Button(L("Закрыть"), systemImage: "xmark", action: close).labelStyle(.iconOnly).barTint() } }
        }
        #if !os(visionOS)
        .tint(.amber)
        #endif
        #endif
    }
}
#endif

extension View {
    /// Значок в шапке экрана. На Vision Pro цвет залил бы всю кнопку: там подложка — стекло системы.
    @ViewBuilder func barTint() -> some View {
        #if os(visionOS)
        tint(nil)
        #else
        tint(.text1)
        #endif
    }
}

extension View {
    func panel(_ shown: Binding<Bool>, onDismiss: (() -> Void)? = nil, @ViewBuilder content: @escaping () -> some View) -> some View {
        #if os(tvOS)
        fullScreenCover(isPresented: shown, onDismiss: onDismiss, content: content)
        #else
        sheet(isPresented: shown, onDismiss: onDismiss, content: content)
        #endif
    }
}

/// Тихая кнопка-строчка рядом с текстом.
struct TextButtonStyle: ButtonStyle {
    var quiet = false
    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration, quiet: quiet) }
    private struct Face: View {
        let configuration: Configuration
        let quiet: Bool
        @Environment(\.isEnabled) private var enabled
        var body: some View {
            #if os(tvOS)
            GhostButtonStyle(compact: true).makeBody(configuration: configuration)
            #else
            configuration.label.font(.onest(14, .semibold, relativeTo: .subheadline)).foregroundStyle(quiet ? Color.text2 : .text1)
                .frame(minWidth: Metrics.touch, minHeight: Metrics.touch).contentShape(.rect).gaze(cornerRadius: Metrics.touch / 2).opacity(!enabled ? 0.4 : configuration.isPressed ? 0.6 : 1)
            #endif
        }
    }
}

struct FieldLabel: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View { Text(text).font(.onest(13, .medium, relativeTo: .footnote)).foregroundStyle(Color.text3) }
}

/// Поле ввода в окне.
struct InputField: View {
    let label: String
    var hint = ""
    @Binding var text: String
    var limit = 100
    var body: some View {
        TextField(hint.isEmpty ? label : hint, text: $text)
            .textFieldStyle(.plain).font(.onest(15)).foregroundStyle(Color.text1)
            #if !os(tvOS)
            .padding(.horizontal, 14).frame(minHeight: 48).background(Color.fill1, in: .rect(cornerRadius: 10))
            #endif
            .accessibilityLabel(label)
            .onChange(of: text) { if $1.count > limit { text = String($1.prefix(limit)) } }
    }
}

/// Человек: картинка или первая буква имени.
struct Avatar: View {
    let name: String
    let url: String?
    var size: CGFloat = 36
    var body: some View {
        let side = size * Metrics.scale
        ZStack {
            Color.ink3
            if let url { RemoteImage(path: url, width: side, symbol: false) } else {
                Text(name.prefix(1).uppercased()).font(.onestFixed(size * 0.42, .semibold)).foregroundStyle(Color.text2)
            }
        }
        .frame(width: side, height: side).clipShape(.circle).accessibilityHidden(true)
    }
}

extension View {
    /// Полоса с главным действием внизу листа. На стекле её нечем подложить, поэтому там список кончается над ней, а не уходит под неё
    func pinned(spacing: CGFloat? = nil, @ViewBuilder _ bar: () -> some View) -> some View {
        #if os(visionOS)
        VStack(spacing: spacing) { self; bar() }
        #else
        safeAreaInset(edge: .bottom, spacing: spacing, content: bar)
        #endif
    }
}

import SwiftUI

/// Крупное название — всегда целиком: у ранобэ бывает в сотню знаков, и оно важнее кегля.
struct Heading: View {
    let text: String
    /// Кегль короткого названия
    let size: CGFloat
    var body: some View {
        let size = size * Format.headingScale(text)
        Text(text).font(.onest(size, .bold, relativeTo: .largeTitle)).tracking(-size / 28)
            .fixedSize(horizontal: false, vertical: true).accessibilityAddTraits(.isHeader)
    }
}

/// Название тайтла: картинкой, если она есть у провайдера, иначе — крупным текстом.
struct TitleHeading: View {
    let card: TitleCard
    /// Кегль короткого названия, когда картинки нет
    let size: CGFloat
    /// В эти размеры картинка вписывается
    let logo: CGSize
    @Environment(AppModel.self) private var app
    @Environment(\.displayScale) private var scale
    @State private var image: CGImage?
    /// Эту картинку получить не вышло
    @State private var broken: URL?

    private var url: URL? { app.api?.image(card.logo, width: RemoteImage.step(logo.width * scale)) }

    var body: some View {
        ZStack(alignment: .bottomLeading) {
            if let url, url != broken {
                if let image {
                    let k = min(logo.width / CGFloat(image.width), logo.height / CGFloat(image.height))
                    Image(decorative: image, scale: 1).resizable().interpolation(.high)
                        .frame(width: CGFloat(image.width) * k, height: CGFloat(image.height) * k)
                        .shadow(color: .black.opacity(0.55), radius: 7, y: 2)
                        .transition(.opacity)
                } else {
                    Color.clear.frame(width: 1, height: logo.height * 0.7)
                }
            } else {
                Heading(text: card.title, size: size)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(card.title).accessibilityAddTraits(.isHeader)
        .task(id: url) {
            image = nil
            guard let url else { return }
            let i = await ImageStore.shared.image(url)
            if Task.isCancelled { return }
            if let i { withAnimation(.easeOut(duration: 0.24)) { image = i } } else { broken = url }
        }
    }
}

/// Описание в несколько строк; «Читать дальше» — только когда текст не поместился.
struct Overview: View {
    let text: String
    var size: CGFloat = 16
    var lines = 3
    @State private var open = false
    @State private var shown: CGFloat = 0
    @State private var full: CGFloat = 0
    private var cut: Bool { full > shown + 2 }

    var body: some View {
        #if os(tvOS)
        // Пульт по тексту не листает: длинное открывается отдельным экраном
        VStack(alignment: .leading, spacing: 14) {
            clipped
            if cut { Button(L("Читать дальше")) { open = true }.buttonStyle(TextButtonStyle()) }
        }
        .fullScreenCover(isPresented: $open) {
            ScrollView { styled.padding(.vertical, 80).frame(maxWidth: 1200).frame(maxWidth: .infinity).focusable() }.background(Color.ink1)
        }
        #else
        VStack(alignment: .leading, spacing: 0) {
            clipped
            if cut || open {
                Button(open ? L("Свернуть") : L("Читать дальше")) { withAnimation(.easeOut(duration: 0.24)) { open.toggle() } }
                    .buttonStyle(TextButtonStyle()).accessibilityHint(open ? "" : L("Описание целиком"))
            }
        }
        #endif
    }

    private var styled: some View { Text(text).font(.onest(size)).lineSpacing(3 * Metrics.scale).foregroundStyle(Color.text2) }
    private var limit: Int? {
        #if os(tvOS)
        lines
        #else
        open ? nil : lines
        #endif
    }
    private var clipped: some View {
        styled.lineLimit(limit).fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { shown = $0 }
            .background(alignment: .top) {
                styled.fixedSize(horizontal: false, vertical: true).hidden().accessibilityHidden(true)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { full = $0 }
            }
    }
}

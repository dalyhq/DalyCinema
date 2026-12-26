import CoreText
import SwiftUI

/// Токены «Темноты»: design/directions/a/styles.css.
extension Color {
    #if os(visionOS)
    // Экран — стекло системы: сквозь него видна комната, и своя заливка сделала бы его чёрной доской
    static let page = Color.clear
    static let ink1 = Color.clear
    static let ink2 = Color.white.opacity(0.08)
    static let ink3 = Color.white.opacity(0.12)
    #else
    /// Подложка экрана
    static let page = Color.black
    static let ink1 = Color(red: 10 / 255, green: 10 / 255, blue: 11 / 255)
    static let ink2 = Color(red: 18 / 255, green: 18 / 255, blue: 19 / 255)
    static let ink3 = Color(red: 28 / 255, green: 28 / 255, blue: 30 / 255)
    #endif
    /// Тёплый белый
    static let text1 = Color(red: 243 / 255, green: 241 / 255, blue: 236 / 255)
    #if os(visionOS)
    // Стекло светлее чёрного: тихий текст на нём должен быть плотнее
    static let text2 = text1.opacity(0.9)
    static let text3 = text1.opacity(0.78)
    static let text4 = text1.opacity(0.5)
    #else
    static let text2 = text1.opacity(0.72)
    static let text3 = text1.opacity(0.56)
    static let text4 = text1.opacity(0.34)
    #endif
    static let hair = Color.white.opacity(0.08)
    static let line = Color.white.opacity(0.16)
    static let fill1 = Color.white.opacity(0.07)
    static let fill2 = Color.white.opacity(0.12)
    static let fill3 = Color.white.opacity(0.18)
    /// Только главное действие, прогресс и активный выбор
    /// Человек сейчас в сети
    static let online = Color(red: 127 / 255, green: 199 / 255, blue: 145 / 255)
    static let amber = Color(red: 247 / 255, green: 164 / 255, blue: 58 / 255)
    static let onAmber = Color(red: 26 / 255, green: 17 / 255, blue: 4 / 255)
}

enum Metrics {
    #if os(tvOS)
    static let pad: CGFloat = 80
    static let still: CGFloat = 400
    static let poster: CGFloat = 240
    static let gap: CGFloat = 40
    static let radius: CGFloat = 12
    static let scale: CGFloat = 1.75
    #elseif os(macOS)
    static let pad: CGFloat = 40
    static let still: CGFloat = 300
    static let poster: CGFloat = 170
    static let gap: CGFloat = 12
    static let radius: CGFloat = 6
    static let scale: CGFloat = 1
    #elseif os(visionOS)
    /// Как у системного заголовка окна: он и содержимое — по одной линии
    static let pad: CGFloat = 24
    static let still: CGFloat = 320
    static let poster: CGFloat = 176
    static let gap: CGFloat = 20
    static let radius: CGFloat = 16
    static let scale: CGFloat = 1
    #else
    static let pad: CGFloat = 16
    static let still: CGFloat = 256
    static let poster: CGFloat = 124
    static let gap: CGFloat = 10
    static let radius: CGFloat = 6
    static let scale: CGFloat = 1
    #endif

    #if os(visionOS)
    /// Выбирают взглядом: цели крупнее, кнопки круглые, текст чуть больше
    static let touch: CGFloat = 60
    static let button: CGFloat = 60
    static let corner: CGFloat = 30
    static let type: CGFloat = 1.12
    #else
    static let touch: CGFloat = 44
    static let button: CGFloat = 50
    static let corner: CGFloat = 10 * scale
    static let type: CGFloat = scale
    #endif
}

extension Font {
    /// Onest; размер растёт вместе с системным. На телевизоре всё крупнее.
    static func onest(_ size: CGFloat, _ weight: Font.Weight = .regular, relativeTo style: Font.TextStyle = .body) -> Font {
        let face = switch weight { case .bold, .heavy, .black: "Bold"; case .semibold: "SemiBold"; case .medium: "Medium"; default: "Regular" }
        return .custom("Onest-\(face)", size: size * Metrics.type, relativeTo: style)
    }
    /// Для мест, где рост текста сломал бы раскладку (плеер, счётчики)
    static func onestFixed(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
        let face = switch weight { case .bold, .heavy, .black: "Bold"; case .semibold: "SemiBold"; case .medium: "Medium"; default: "Regular" }
        return .custom("Onest-\(face)", fixedSize: size * Metrics.type)
    }
}

enum Fonts {
    static func register() {
        let urls = ["Regular", "Medium", "SemiBold", "Bold"].compactMap { Bundle.main.url(forResource: "Onest-\($0)", withExtension: "ttf") }
        CTFontManagerRegisterFontURLs(urls as CFArray, .process, true, nil)
    }
}

/// Знак «Проектор»: экран, луч, объектив — design/brand/glyph.svg.
struct Glyph: Shape {
    func path(in r: CGRect) -> Path {
        let k = min(r.width, r.height) / 100
        var p = Path()
        p.addPath(Path { $0.move(to: .init(x: 19, y: 25)); $0.addLine(to: .init(x: 19, y: 75)) }
            .strokedPath(.init(lineWidth: 10.5, lineCap: .round)))
        let beam = Path { $0.move(to: .init(x: 35, y: 31)); $0.addLine(to: .init(x: 35, y: 69)); $0.addLine(to: .init(x: 66, y: 50)); $0.closeSubpath() }
        p = p.union(beam).union(beam.strokedPath(.init(lineWidth: 8, lineJoin: .round)))
        p.addEllipse(in: .init(x: 74.5, y: 42.5, width: 15, height: 15))
        return p.applying(.init(translationX: r.midX - 50 * k, y: r.midY - 50 * k).scaledBy(x: k, y: k))
    }
}

struct Logo: View {
    var size: CGFloat = 18
    var body: some View {
        HStack(spacing: size * 0.5) {
            Glyph().fill(Color.amber).frame(width: size * 1.45, height: size * 1.45)
            Text(verbatim: "DalyCinema").font(.onestFixed(size, .bold)).tracking(-size * 0.025).foregroundStyle(Color.text1)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("DalyCinema")
    }
}

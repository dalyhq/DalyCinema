#if SELF_UPDATE
import SwiftUI

/// Вышла новая версия: одна строка вверху «Настроек», и весь ход — в ней же.
struct UpdateRow: View {
    let version: String
    let step: Updates.Step
    let run: () -> Void

    private var note: String? {
        switch step {
        case .idle: nil
        case .loading: L("Скачиваем…")
        case .installing: L("Устанавливаем…")
        case .failed: L("Не получилось обновить")
        case .byHand: L("Закройте DalyCinema и\u{00A0}перетащите новую в\u{00A0}«Программы»")
        }
    }
    private var part: Double? { switch step { case .loading(let p): p; case .installing: 1; default: nil } }

    var body: some View {
        HStack(spacing: 16) {
            VStack(alignment: .leading, spacing: 2) {
                Text(L("Вышла версия \(version)")).font(.onest(16))
                if let note { Text(note).font(.onest(13, relativeTo: .footnote)).opacity(0.6) }
            }
            Spacer(minLength: 0)
            Button(L("Обновить"), action: run).buttonStyle(GhostButtonStyle(compact: true)).disabled(part != nil).opacity(part == nil ? 1 : 0.4)
        }
        .foregroundStyle(Color.text1).frame(minHeight: 60)
        .overlay(alignment: .bottom) {
            if let part {
                Capsule().fill(Color.fill2).overlay(alignment: .leading) { GeometryReader { g in Capsule().fill(Color.amber).frame(width: g.size.width * part) } }
                    .frame(height: 3).accessibilityElement().accessibilityLabel(note ?? "").accessibilityValue(Text(part, format: .percent.precision(.fractionLength(0))))
            }
        }
        .animation(.easeOut(duration: 0.2), value: step)
    }
}
#endif

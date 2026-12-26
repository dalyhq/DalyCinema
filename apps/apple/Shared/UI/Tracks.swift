import SwiftUI

extension AudioTrack {
    /// Что помнит сервер, чтобы найти эту же озвучку в другой серии и другой раздаче: студию узнаём не всегда, поэтому и подпись, и место.
    func prefs(in all: [AudioTrack]) -> [String: JSONBody.Value] {
        ["audioLang": .maybe(lang), "audioStudioId": .maybe(studioId), "dubType": .string(dubType.rawValue), "audioName": .maybe(title),
         "audioIndex": all.firstIndex { $0.id == id }.map { .int($0) } ?? .null]
    }
}

/// Строка выбора: название, подробности, янтарная галочка.
struct OptionRow: View {
    let name: String
    var meta: String?
    let selected: Bool
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            HStack(spacing: 14 * Metrics.scale) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(name).font(.onest(15, .medium)).foregroundStyle(selected ? Color.text1 : .text2)
                    if let meta, !meta.isEmpty { Text(meta).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3) }
                }
                Spacer(minLength: 8)
                Image(systemName: "checkmark").font(.system(size: 15 * Metrics.scale, weight: .semibold)).foregroundStyle(Color.amber).opacity(selected ? 1 : 0)
            }
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, minHeight: max(56, Metrics.touch), alignment: .leading)
            .padding(.vertical, 4)
            #if os(tvOS)
            .padding(.horizontal, 24)
            #endif
        }
        #if os(tvOS)
        .buttonStyle(TVRowStyle())
        #else
        .buttonStyle(PlainPress())
        .overlay(alignment: .top) { Rectangle().fill(Color.hair).frame(height: 1) }
        #endif
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

#if os(tvOS)
struct TVRowStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Row(configuration: configuration) }
    private struct Row: View {
        let configuration: Configuration
        @Environment(\.isFocused) private var focused
        var body: some View {
            configuration.label.background(focused ? Color.fill3 : .clear, in: .rect(cornerRadius: 14))
                .opacity(configuration.isPressed ? 0.7 : 1).animation(.easeOut(duration: 0.15), value: focused)
        }
    }
}
#endif

/// Озвучка и субтитры — одинаково на странице тайтла и в плеере; версия — только до просмотра.
struct TrackOptions: View {
    enum Part { case audio, subtitles, version }
    let version: Version?
    let versions: [Version]
    let audioId: String?
    let subtitleId: String?
    var parts: [Part] = [.audio, .subtitles, .version]
    let onAudio: (AudioTrack) -> Void
    let onSubtitle: (SubtitleTrack?) -> Void
    /// В плеере версия — часть «Качества», здесь её не повторяем
    var onVersion: (Version) -> Void = { _ in }
    /// Основная ли это озвучка для всех серий; nil — не сериал
    var audioKept: Bool?
    var onKeepAudio: () -> Void = {}
    /// Сдвиг выбранных субтитров; nil — сдвигать нечего
    var offset: Int?
    var onOffset: (Int) -> Void = { _ in }

    var body: some View {
        VStack(alignment: .leading, spacing: 24 * Metrics.scale) {
            ForEach(Array(parts.enumerated()), id: \.offset) { _, p in
                switch p {
                case .audio:
                    group(L("Озвучка")) {
                        ForEach(version?.audio ?? []) { a in
                            OptionRow(name: Format.audioName(a), meta: Format.audioMeta(a), selected: a.id == audioId) { onAudio(a) }
                        }
                        if let audioKept, (version?.audio.count ?? 0) > 1 { mainAudio(audioKept) }
                    }
                case .subtitles:
                    group(L("Субтитры")) {
                        OptionRow(name: L("Выключены"), selected: subtitleId == nil) { onSubtitle(nil) }
                        ForEach(version?.subtitles ?? []) { s in
                            OptionRow(name: Format.subtitleName(s), meta: Format.subtitleMeta(s), selected: s.id == subtitleId) { onSubtitle(s) }
                        }
                        if let offset { OffsetRow(ms: offset, set: onOffset).padding(.top, 14 * Metrics.scale) }
                    }
                case .version:
                    if versions.count > 1 {
                        group(L("Версия")) {
                            ForEach(versions) { v in OptionRow(name: v.label, meta: Format.versionMeta(v), selected: v.id == version?.id) { onVersion(v) } }
                        }
                    }
                }
            }
        }
    }

    /// Выбранная рукой уже основная; подобранную сервером можно закрепить.
    @ViewBuilder private func mainAudio(_ kept: Bool) -> some View {
        if kept {
            HStack(spacing: 8) {
                Image(systemName: "checkmark").foregroundStyle(Color.amber)
                Text(L("Основная для всех серий")).foregroundStyle(Color.text2)
            }
            .font(.onest(13, .medium, relativeTo: .footnote)).padding(.top, 14 * Metrics.scale).accessibilityElement(children: .combine)
        } else {
            Button(action: onKeepAudio) { Label(L("Сделать основной для всех серий"), systemImage: "pin") }
                .buttonStyle(GhostButtonStyle(compact: true)).padding(.top, 14 * Metrics.scale)
        }
    }

    private func group(_ title: String, @ViewBuilder _ rows: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title).font(.onest(15, .semibold, relativeTo: .subheadline)).foregroundStyle(Color.text1).padding(.bottom, 8)
                .accessibilityAddTraits(.isHeader)
            rows()
        }
    }
}

/// Сдвиг субтитров: шаг 50 мс, удержание шагает дальше.
struct OffsetRow: View {
    let ms: Int
    let set: (Int) -> Void
    var body: some View {
        VStack(alignment: .leading, spacing: 8 * Metrics.scale) {
            #if os(tvOS)
            HStack(spacing: 24) { step(-50); value; step(50); reset }
            #else
            HStack(spacing: 10) {
                Text(L("Сдвиг")).font(.onest(15, .medium)).foregroundStyle(Color.text2)
                Spacer(minLength: 0)
                step(-50); value; step(50)
            }
            #endif
            HStack {
                Text(L("Плюс — позже, минус — раньше. Только для\u{00A0}вас.")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                Spacer(minLength: 0)
                #if !os(tvOS)
                reset
                #endif
            }
            .frame(minHeight: Metrics.scale > 1 ? nil : 44)
        }
    }
    private var value: some View {
        Text(Format.offset(ms)).font(.onest(15, .medium)).monospacedDigit().foregroundStyle(Color.text1).frame(minWidth: 76 * Metrics.scale)
            .accessibilityLabel(L("Сдвиг субтитров")).accessibilityValue(Format.offset(ms))
    }
    private func step(_ by: Int) -> some View {
        Button { set(ms + by) } label: { Image(systemName: by < 0 ? "minus" : "plus").frame(width: 16 * Metrics.scale, height: 20 * Metrics.scale) }
            .buttonStyle(GhostButtonStyle(compact: true)).buttonRepeatBehavior(.enabled)
            .accessibilityLabel(by < 0 ? L("Субтитры раньше на 50 мс") : L("Субтитры позже на 50 мс"))
    }
    @ViewBuilder private var reset: some View {
        if ms != 0 { Button(L("Сбросить")) { set(0) }.buttonStyle(TextButtonStyle(quiet: true)) }
    }
}

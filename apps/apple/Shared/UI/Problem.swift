import SwiftUI

/// Настройки → Аккаунт → «Сообщить о проблеме». Старый сервер и гость такого не умеют — строки нет.
struct ProblemScreen: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var busy = false

    private var words: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        Form {
            Section {
                #if os(tvOS)
                TextField(L("Что вы\u{00A0}делали и\u{00A0}что пошло не\u{00A0}так"), text: $text).accessibilityLabel(L("Что случилось"))
                #else
                TextField(L("Что случилось"), text: $text, prompt: Text(L("Что вы\u{00A0}делали и\u{00A0}что пошло не\u{00A0}так")), axis: .vertical).lineLimit(5...12)
                    .textFieldStyle(.plain).labelsHidden().accessibilityLabel(L("Что случилось")).inputBox()
                #endif
                Text(app.me?.problems == "developers" && app.settings?.shareProblems != false
                    ? L("Сообщение увидят администратор и\u{00A0}разработчики. Версия добавится сама. Имена, адреса и\u{00A0}названия фильмов мы\u{00A0}вырезаем, но\u{00A0}лучше их\u{00A0}не\u{00A0}писать.")
                    : L("Сообщение увидит администратор сервера."))
                    .font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                #if os(tvOS)
                Button(L("Отправить"), action: send).disabled(busy || words.isEmpty)
                #else
                Button(L("Отправить"), action: send).buttonStyle(PlayButtonStyle()).disabled(busy || words.isEmpty)
                #endif
            }
            .quietRows()
            #if !os(tvOS)
            .listRowSeparator(.hidden)
            #endif
        }
        .quietForm(L("Сообщить о\u{00A0}проблеме"))
    }

    private func send() {
        guard let api = app.api else { return }
        busy = true
        let body = JSONBody(["text": .string(String(words.prefix(2000))), "app": .string(Self.version), "system": .string(Self.system)])
        Task {
            do {
                try await api.call("POST", "/api/problems", body)
                app.say(L("Спасибо, сообщение отправлено"))
                dismiss()
            } catch { app.handle(error) }
            busy = false
        }
    }

    private static var version: String { Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "" }
    private static var system: String {
        let v = ProcessInfo.processInfo.operatingSystemVersion
        #if os(macOS)
        let name = "macOS"
        #elseif os(tvOS)
        let name = "tvOS"
        #elseif os(visionOS)
        let name = "visionOS"
        #else
        let name = "iOS"
        #endif
        return "\(name) \(v.majorVersion).\(v.minorVersion)"
    }
}

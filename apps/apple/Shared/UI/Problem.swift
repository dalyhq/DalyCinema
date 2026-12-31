import ImageIO
#if !os(tvOS)
import PhotosUI
#endif
import SwiftUI
import UniformTypeIdentifiers

/// Настройки → Аккаунт → «Сообщить о проблеме». Старый сервер и гость такого не умеют — строки нет.
struct ProblemScreen: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var busy = false
    @State private var shot: Shot?
    #if os(macOS)
    @State private var picking = false
    #elseif !os(tvOS)
    @State private var photo: PhotosPickerItem?
    #endif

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
                #if !os(tvOS)
                picture
                #endif
                Text(app.me?.problems == "developers" && app.settings?.shareProblems != false
                    ? L("Сообщение увидят администратор и\u{00A0}разработчики. Версия и\u{00A0}последние шаги добавятся сами. Имена, адреса и\u{00A0}названия фильмов мы\u{00A0}вырезаем, но\u{00A0}лучше их\u{00A0}не\u{00A0}писать.")
                    : L("Сообщение увидит администратор сервера."))
                    .font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                if shot != nil {
                    Text(L("Снимок уйдёт как есть: проверьте, что на\u{00A0}нём нет лишнего.")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                }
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
        let body = Letter(text: String(words.prefix(2000)), screen: Trail.place, app: About.version, system: About.system, trail: Trail.steps, shot: shot?.data.base64EncodedString())
        Task {
            do {
                try await api.call("POST", "/api/problems", body)
                app.say(L("Спасибо, сообщение отправлено"))
                dismiss()
            } catch { app.handle(error) }
            busy = false
        }
    }

    private struct Letter: Encodable { var text: String; var screen: String?; var app: String; var system: String; var trail: [Trail.Step]; var shot: String? }

    #if !os(tvOS)
    @ViewBuilder private var picture: some View {
        if let shot {
            HStack(spacing: 14) {
                Image(decorative: shot.image, scale: 1).resizable().frame(width: shot.small.width, height: shot.small.height).clipShape(.rect(cornerRadius: 8))
                Button(L("Убрать")) { self.shot = nil }.buttonStyle(.plain).foregroundStyle(Color.text2).frame(minHeight: 44)
            }
        } else {
            #if os(macOS)
            Button { picking = true } label: { add }.buttonStyle(.plain)
                .fileImporter(isPresented: $picking, allowedContentTypes: [.image]) { r in
                    guard case .success(let url) = r else { return }
                    let open = url.startAccessingSecurityScopedResource()
                    defer { if open { url.stopAccessingSecurityScopedResource() } }
                    take(try? Data(contentsOf: url))
                }
            #else
            PhotosPicker(selection: $photo, matching: .images, preferredItemEncoding: .compatible) { add }.buttonStyle(.plain)
                .onChange(of: photo) {
                    guard let photo else { return }
                    self.photo = nil
                    Task { take(try? await photo.loadTransferable(type: Data.self)) }
                }
            #endif
        }
    }
    private var add: some View { Label(L("Приложить снимок экрана"), systemImage: "photo").foregroundStyle(Color.text1).frame(minHeight: 44).contentShape(.rect) }
    private func take(_ data: Data?) {
        shot = data.flatMap(Shot.init)
        if shot == nil { app.say(L("Не получилось открыть картинку")) }
    }
    #endif
}

/// Снимок для сообщения: небольшой JPEG без сведений о съёмке.
struct Shot {
    let data: Data
    let image: CGImage
    /// Место на экране: не больше 160×120
    var small: CGSize {
        let k = min(1, 160 / Double(image.width), 120 / Double(image.height))
        return CGSize(width: Double(image.width) * k, height: Double(image.height) * k)
    }

    init?(_ raw: Data) {
        let small: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: 1600, kCGImageSourceCreateThumbnailWithTransform: true]
        let out = NSMutableData()
        guard let source = CGImageSourceCreateWithData(raw as CFData, nil), let image = CGImageSourceCreateThumbnailAtIndex(source, 0, small as CFDictionary),
              let file = CGImageDestinationCreateWithData(out, UTType.jpeg.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(file, image, [kCGImageDestinationLossyCompressionQuality: 0.85] as CFDictionary)
        guard CGImageDestinationFinalize(file) else { return nil }
        (self.data, self.image) = (out as Data, image)
    }
}

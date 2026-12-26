import CoreImage.CIFilterBuiltins
import SwiftUI
#if !os(tvOS)
import AuthenticationServices
#endif

/// Всё до главной: адрес сервера, вход по коду, ожидание роли.
struct GateView: View {
    @Environment(AppModel.self) private var app
    var body: some View {
        ZStack {
            Color.page.ignoresSafeArea()
            switch app.phase {
            case .launching, .ready: Glyph().fill(Color.amber).frame(width: 72 * Metrics.scale, height: 72 * Metrics.scale)
            case .server(let error): ServerForm(error: error)
            case .login(let methods, let error): LoginView(methods: methods, error: error)
            #if !os(tvOS)
            case .offline where app.downloads.done:
                Section_ { DownloadsScreen(alone: true) }
            #endif
            case .offline(let why):
                MessageView(symbol: "wifi.slash", title: L("Сервер не отвечает"), text: why == L("Сервер не отвечает") ? app.serverHost : "\(app.serverHost)\n\(why)", action: (L("Повторить"), { Task { await app.launch() } }))
                    // Сервер вернулся — человек уже внутри, нажимать ничего не нужно
                    .task { while !Task.isCancelled { try? await Task.sleep(for: .seconds(5)); if !Task.isCancelled { await app.launch() } } }
                    .safeAreaInset(edge: .bottom) { change }
            case .waiting(let me):
                MessageView(symbol: "hourglass", title: L("Ждём доступа"), text: L("\(me.name), вы вошли. Осталось, чтобы администратор сервера выдал вам роль зрителя."), action: (L("Проверить"), { Task { await app.loadMe() } }))
                    .safeAreaInset(edge: .bottom) { change }
            }
        }
        .foregroundStyle(Color.text1)
    }
    private var change: some View {
        Button(L("Другой сервер")) { Task { await app.changeServer() } }.font(.onest(15, .medium)).foregroundStyle(Color.text2)
        #if os(tvOS)
            .buttonStyle(GhostButtonStyle())
        #else
            .buttonStyle(PlainPress())
        #endif
            .padding(24)
    }
}

private struct ServerForm: View {
    let error: String?
    @Environment(AppModel.self) private var app
    @State private var address = ""
    @State private var busy = false
    @FocusState private var focused: Bool
    /// Человек уже вошёл на другом своём устройстве
    @State private var passes: [Pass] = []
    @State private var byHand = false
    @State private var problem: String?
    var body: some View {
        Group { if passes.isEmpty || byHand { form } else { welcome } }
            .frame(maxWidth: 420 * Metrics.scale).padding(24)
            // Связка ключей на новом устройстве доезжает не сразу. Кто уже набирает адрес, тому не мешаем
            .task { while !Task.isCancelled { if !busy { passes = Pass.all() }; if passes.isEmpty, !address.isEmpty { byHand = true }; try? await Task.sleep(for: .seconds(3)) } }
    }
    private var welcome: some View {
        VStack(alignment: .leading, spacing: 18 * Metrics.scale) {
            Logo(size: 22 * Metrics.scale).padding(.bottom, 12)
            Text(L("С возвращением")).font(.onest(30, .bold, relativeTo: .title)).accessibilityAddTraits(.isHeader)
            Text(L("Вы уже вошли на другом своём устройстве, набирать ничего не нужно.")).font(.onest(16)).foregroundStyle(Color.text2).fixedSize(horizontal: false, vertical: true)
            ForEach(passes) { pass in
                VStack(alignment: .leading, spacing: 8 * Metrics.scale) {
                    Button { run { problem = await app.enter(pass); if problem != nil { passes = Pass.all() } } } label: { if busy { ProgressView().tint(.onAmber) } else { Text(L("Продолжить как \(pass.name)")).lineLimit(1) } }
                        .buttonStyle(PlayButtonStyle(wide: true)).disabled(busy)
                    Text(pass.host).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text3).frame(maxWidth: .infinity)
                }
            }
            if let problem { note(problem) }
            Button(L("Ввести адрес")) { byHand = true }.buttonStyle(TextButtonStyle(quiet: true)).disabled(busy)
        }
    }
    private func note(_ text: String) -> some View { Label(text, systemImage: "exclamationmark.circle").font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text1) }
    private var form: some View {
        VStack(alignment: .leading, spacing: 18 * Metrics.scale) {
            Logo(size: 22 * Metrics.scale).padding(.bottom, 12)
            Text(L("Где ваш кинозал?")).font(.onest(30, .bold, relativeTo: .title)).accessibilityAddTraits(.isHeader)
            Text(L("Введите адрес своего сервера DalyCinema.")).font(.onest(16)).foregroundStyle(Color.text2).fixedSize(horizontal: false, vertical: true)
            TextField("cinema.example.com", text: $address)
                .textContentType(.URL).autocorrectionDisabled().focused($focused).submitLabel(.go).onSubmit(go)
                .font(.onest(17))
            #if os(iOS) || os(visionOS)
                .keyboardType(.URL).textInputAutocapitalization(.never)
            #endif
            #if !os(tvOS)
                .textFieldStyle(.plain).padding(.horizontal, 16).frame(minHeight: 52)
                .background(Color.fill1, in: .rect(cornerRadius: 10)).overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(focused ? Color.amber : .line))
            #endif
            if let error = problem ?? error { note(error) }
            Button(action: go) { if busy { ProgressView().tint(.onAmber) } else { Text(L("Подключиться")) } }
                .buttonStyle(PlayButtonStyle(wide: true)).disabled(busy || address.trimmingCharacters(in: .whitespaces).isEmpty)
            Wrap(spacing: 24 * Metrics.scale, line: Metrics.scale > 1 ? 20 : 4) {
                if AppModel.demoServer != nil { Button(L("Попробовать демо")) { run { await app.tryDemo() } }.buttonStyle(TextButtonStyle()).disabled(busy) }
                if !passes.isEmpty { Button(L("Назад")) { byHand = false }.buttonStyle(TextButtonStyle(quiet: true)).disabled(busy) }
                PolicyButton(url: PolicyButton.project).buttonStyle(TextButtonStyle(quiet: true))
            }
        }
        .onAppear { focused = true }
    }
    private func go() { problem = nil; run { await app.connect(address) } }
    private func run(_ work: @escaping () async -> Void) {
        guard !busy else { return }
        busy = true
        Task { await work(); busy = false }
    }
}

private struct LoginView: View {
    let methods: AuthMethods
    let error: String?
    @Environment(AppModel.self) private var app
    @Environment(\.openURL) private var openURL
    @State private var code: DeviceStart?
    @State private var problem: String?
    @State private var waiting = false
    @State private var attempt = 0
    @State private var byName = false
    @State private var guest = false
    #if os(iOS) || os(visionOS)
    @State private var web = WebLogin()
    #endif

    var body: some View {
        Group {
            #if os(tvOS)
            tv
            #else
            handheld
            #endif
        }
        .task(id: attempt) {
            #if os(tvOS)
            await start()
            #else
            if attempt > 0 { await start() }
            #endif
        }
        .panel($byName) { NameLogin().environment(app) }
    }

    /// Кроме главного входа через сайт — только то, что умеет сервер
    @ViewBuilder private var others: some View {
        if methods.local == true { Button(L("По\u{00A0}имени и\u{00A0}паролю")) { byName = true } }
        if methods.demo == true { Button(L("Попробовать демо"), action: demo).disabled(guest) }
        Button(L("Другой сервер")) { Task { await app.changeServer() } }
    }
    private func demo() {
        guest = true
        problem = nil
        Task {
            do { try await app.enter("demo") } catch { problem = error.localizedDescription }
            guest = false
        }
    }

    // MARK: Телефон, планшет, компьютер

    #if !os(tvOS)
    private var handheld: some View {
        VStack(spacing: 16) {
            Spacer()
            Glyph().fill(Color.amber).frame(width: 84, height: 84)
            Text(methods.serverName).font(.onest(30, .bold, relativeTo: .title)).multilineTextAlignment(.center).accessibilityAddTraits(.isHeader)
            Text(app.serverHost).font(.onest(15)).foregroundStyle(Color.text3)
            Spacer()
            if let code, waiting {
                VStack(spacing: 6) {
                    Text(L("Подтвердите вход на сайте. Код должен совпасть:")).font(.onest(14)).foregroundStyle(Color.text2).multilineTextAlignment(.center)
                    Text(code.userCode).font(.onestFixed(30, .bold)).monospacedDigit().tracking(3).textSelection(.enabled)
                        .accessibilityLabel(L("Код \(code.userCode.map(String.init).joined(separator: " "))"))
                }
                .padding(.bottom, 8)
            }
            if let p = problem ?? error { Text(p).font(.onest(14)).foregroundStyle(Color.text1).multilineTextAlignment(.center) }
            Button { if waiting, let code { openPage(code) } else { attempt += 1 } } label: { Text(waiting ? L("Открыть сайт ещё раз") : methods.oidc.map { L("Войти через \($0.name)") } ?? L("Войти")) }
                .buttonStyle(PlayButtonStyle(wide: true)).keyboardShortcut(.defaultAction)
            VStack(spacing: 0) { others }.buttonStyle(TextButtonStyle(quiet: true))
        }
        .frame(maxWidth: 380).padding(24)
    }
    private func openPage(_ c: DeviceStart) {
        guard let url = app.api?.resolve(c.verifyUrl) else { return }
        #if os(iOS) || os(visionOS)
        web.open(url)
        #else
        openURL(url)
        #endif
    }
    #endif

    // MARK: Телевизор

    #if os(tvOS)
    private var tv: some View {
        HStack(spacing: 120) {
            VStack(alignment: .leading, spacing: 28) {
                Logo(size: 34)
                Text(L("Вход на «\(methods.serverName)»")).font(.onest(32, .bold))
                Text(L("Наведите камеру телефона на код или откройте на любом устройстве")).font(.onest(17)).foregroundStyle(Color.text2)
                if let code { Text(page(code)).font(.onest(20, .semibold)) }
                Text(code?.userCode ?? "······").font(.custom("Onest-Bold", fixedSize: 110)).tracking(12).foregroundStyle(code == nil ? Color.text4 : .text1)
                    .accessibilityLabel(code.map { L("Код \($0.userCode.map(String.init).joined(separator: " "))") } ?? L("Получаем код"))
                if let p = problem ?? error { Text(p).font(.onest(16)).foregroundStyle(Color.text2) }
                Wrap(spacing: 24) {
                    if problem != nil { Button(L("Новый код")) { attempt += 1 }.buttonStyle(PlayButtonStyle()) }
                    others.buttonStyle(GhostButtonStyle())
                }
                .focusSection()
            }
            .frame(maxWidth: 920, alignment: .leading)
            if let code, let url = app.api?.resolve(code.verifyUrl), let qr = QR.image(url.absoluteString) {
                Image(decorative: qr, scale: 1).interpolation(.none).resizable().frame(width: 420, height: 420).padding(28).background(.white, in: .rect(cornerRadius: 28))
            }
        }
        .padding(80)
    }
    private func page(_ c: DeviceStart) -> String {
        guard let u = app.api?.resolve(c.verifyUrl), let h = u.host() else { return c.verifyUrl }
        return h + (u.port.map { ":\($0)" } ?? "") + u.path()
    }
    #endif

    private func start() async {
        guard let api = app.api else { return }
        problem = nil
        do {
            let c: DeviceStart = try await api.send("POST", "/api/auth/device/start", JSONBody(["name": .string(DeviceInfo.name), "platform": .string(Caps.current().platform)]))
            code = c
            waiting = true
            defer { waiting = false }
            #if !os(tvOS)
            openPage(c)
            #endif
            let deadline = Date.now.addingTimeInterval(Double(c.expiresInMs) / 1000)
            while Date.now < deadline {
                try await Task.sleep(for: .milliseconds(max(1000, c.intervalMs)))
                do {
                    let r: DevicePoll = try await api.send("POST", "/api/auth/device/poll", JSONBody(["deviceCode": .string(c.deviceCode)]))
                    if r.status == "ok", let t = r.token {
                        #if os(iOS) || os(visionOS)
                        web.close()
                        #endif
                        await app.signedIn(token: t)
                        return
                    }
                } catch APIError.offline { continue } // моргнула сеть — код ещё жив
            }
            expired()
        } catch is CancellationError {} catch let e as APIError where e.isNotFound { expired() } catch { problem = error.localizedDescription }
    }
    private func expired() {
        code = nil
        #if os(tvOS)
        attempt += 1
        #else
        problem = L("Код устарел. Попробуйте ещё раз")
        #endif
    }
}

/// Вход по имени и паролю: для своих учётных записей сервера, без сайта и без провайдера.
private struct NameLogin: View {
    @Environment(AppModel.self) private var app
    @State private var name = ""
    @State private var password = ""
    @State private var problem: String?
    @State private var busy = false
    @FocusState private var focus: Field?
    private enum Field { case name, password }
    private var ready: Bool { !busy && !name.trimmingCharacters(in: .whitespaces).isEmpty && !password.isEmpty }

    var body: some View {
        Panel(title: L("Вход"), tall: false) {
            VStack(alignment: .leading, spacing: 14 * Metrics.scale) {
                field(TextField(L("Имя"), text: $name).textContentType(.username).submitLabel(.next).onSubmit { focus = .password }, .name)
                #if os(iOS) || os(visionOS)
                    .textInputAutocapitalization(.never)
                #endif
                field(SecureField(L("Пароль"), text: $password).textContentType(.password).submitLabel(.go).onSubmit(go), .password)
                #if os(iOS) || os(visionOS)
                    // На русской раскладке под точками не видно, что набрана кириллица
                    .keyboardType(.asciiCapable)
                #endif
                if let problem { Text(problem).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text1) }
                Button(action: go) { if busy { ProgressView().tint(.onAmber) } else { Text(L("Войти")) } }.buttonStyle(PlayButtonStyle(wide: true)).disabled(!ready).padding(.top, 6)
            }
            .frame(maxWidth: 420 * Metrics.scale)
            .frame(maxWidth: .infinity, alignment: Metrics.scale > 1 ? .leading : .center)
        }
        .onAppear { focus = .name }
    }
    private func field(_ input: some View, _ f: Field) -> some View {
        input.autocorrectionDisabled().focused($focus, equals: f).font(.onest(17))
        #if !os(tvOS)
            .textFieldStyle(.plain).padding(.horizontal, 16).frame(minHeight: 52).background(Color.fill1, in: .rect(cornerRadius: 10))
        #endif
    }
    private func go() {
        guard ready else { return }
        (busy, problem) = (true, nil)
        Task {
            // Вошли — окно закроется вместе с экраном входа
            do { try await app.enter("local", ["login": .string(name.trimmingCharacters(in: .whitespaces)), "password": .string(password)]) } catch { problem = error.localizedDescription }
            busy = false
        }
    }
}

/// «Политика конфиденциальности»: страница сервера. На телевизоре браузера нет — показываем адрес и код для телефона.
struct PolicyButton: View {
    let url: URL
    /// Пока сервер не выбран
    static let project = URL(string: "https://cinema.daly.rest/privacy")!
    @Environment(\.openURL) private var openURL
    @State private var shown = false
    var body: some View {
        #if os(tvOS)
        Button(L("Политика конфиденциальности")) { shown = true }
            .panel($shown) {
                Panel(title: L("Политика конфиденциальности")) {
                    HStack(alignment: .center, spacing: 80) {
                        if let qr = QR.image(url.absoluteString) {
                            Image(decorative: qr, scale: 1).interpolation(.none).resizable().frame(width: 420, height: 420).padding(28).background(.white, in: .rect(cornerRadius: 28))
                        }
                        VStack(alignment: .leading, spacing: 20) {
                            Text(L("Наведите камеру телефона или откройте на\u{00A0}любом устройстве")).font(.onest(17)).foregroundStyle(Color.text2)
                            Text(url.absoluteString.replacing("https://", with: "")).font(.onest(20, .semibold)).foregroundStyle(Color.text1)
                        }
                        .focusable()
                    }
                }
            }
        #else
        Button(L("Политика конфиденциальности")) { openURL(url) }
        #endif
    }
}

@MainActor enum DeviceInfo {
    static var name: String {
        #if os(macOS)
        Host.current().localizedName ?? "Mac"
        #else
        UIDevice.current.name
        #endif
    }
}

enum QR {
    static func image(_ s: String) -> CGImage? {
        let f = CIFilter.qrCodeGenerator()
        f.message = Data(s.utf8)
        f.correctionLevel = "M"
        guard let out = f.outputImage?.transformed(by: .init(scaleX: 12, y: 12)) else { return nil }
        return CIContext().createCGImage(out, from: out.extent)
    }
}

#if os(iOS) || os(visionOS)
/// Страница подтверждения в системном окне: там уже есть вход человека из Safari.
@MainActor
final class WebLogin: NSObject, ASWebAuthenticationPresentationContextProviding {
    private var session: ASWebAuthenticationSession?
    func open(_ url: URL) {
        close()
        // Сайт ничего не возвращает: токен приходит опросом, окно закрываем сами
        let s = ASWebAuthenticationSession(url: url, callback: .customScheme("dalycinema")) { @Sendable _, _ in }
        s.presentationContextProvider = self
        s.start()
        session = s
    }
    func close() { session?.cancel(); session = nil }
    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first ?? ASPresentationAnchor()
    }
}
#endif

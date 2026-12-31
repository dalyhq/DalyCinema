import SwiftUI

/// Лицо друга; точка — он сейчас в сети.
struct FriendFace: View {
    let name: String
    let url: String?
    var online = false
    var size: CGFloat = 40
    var body: some View {
        Avatar(name: name, url: url, size: size).overlay(alignment: .bottomTrailing) {
            if online { Circle().fill(Color.online).stroke(.black, lineWidth: 2).frame(width: size * 0.28 * Metrics.scale, height: size * 0.28 * Metrics.scale) }
        }
    }
}

private struct Face<Trailing: View>: View {
    let name: String
    let url: String?
    var online = false
    var note: String?
    var bright = false
    @ViewBuilder var trailing: Trailing
    var body: some View {
        HStack(spacing: 14 * Metrics.scale) {
            FriendFace(name: name, url: url, online: online)
            VStack(alignment: .leading, spacing: 2) {
                Text(name).font(.onest(16, .medium)).foregroundStyle(Color.text1).lineLimit(1)
                if let note { Text(note).font(.onest(13, relativeTo: .footnote)).foregroundStyle(bright ? Color.text2 : .text3).lineLimit(2) }
            }
            .multilineTextAlignment(.leading)
            Spacer(minLength: 8)
            trailing
        }
        .frame(minHeight: 64 * Metrics.scale)
    }
}

private struct Rows<T: Identifiable, Row: View>: View {
    var title: String?
    var note: String?
    let items: [T]
    @ViewBuilder let row: (T) -> Row
    var body: some View {
        if !items.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                if let title { Text(title).font(.onest(19, .semibold, relativeTo: .title3)).foregroundStyle(Color.text1).accessibilityAddTraits(.isHeader).padding(.bottom, note == nil ? 10 : 2) }
                if let note { Text(note).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3).padding(.bottom, 10) }
                ForEach(items) { i in row(i).overlay(alignment: .top) { Rectangle().fill(Color.hair).frame(height: 1) } }
            }
            #if os(tvOS)
            .focusSection()
            #endif
        }
    }
}

struct FriendsScreen: View {
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @State private var list = Loader<FriendList>()
    @State private var adding = false
    @State private var busy = false
    @State private var parting: FriendBrief?

    var body: some View {
        Group {
            if let v = list.value { content(v) } else if let e = list.error {
                MessageView(symbol: "wifi.exclamationmark", title: L("Не загрузилось"), text: e, action: (L("Повторить"), { Task { await load() } }))
            } else { LoadingView() }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.page)
        #if !os(tvOS)
        .navigationTitle(L("Друзья"))
        .refreshable { await load() }
        .toolbar { ToolbarItem(placement: .primaryAction) { Button(L("Добавить друга"), systemImage: "person.badge.plus") { adding = true }.barTint() } }
        #endif
        .task {
            // Кто что смотрит, меняется само
            while !Task.isCancelled { await load(); try? await Task.sleep(for: .seconds(30)) }
        }
        .panel($adding, onDismiss: { Task { await load() } }) { AddFriend(link: list.value?.link, provider: list.value?.provider).environment(app) }
        .confirmationDialog(L("Убрать из друзей: \(parting?.name ?? "")?"), isPresented: Binding { parting != nil } set: { if !$0 { parting = nil } }, titleVisibility: .visible, presenting: parting) { p in
            Button(L("Убрать"), role: .destructive) { drop(p.id) }
            Button(L("Отмена"), role: .cancel) {}
        } message: { _ in Text(FriendScreen.partNote(list.value?.shared)) }
    }
    private func load() async { await list.load(app) { try await $0.get("/api/friends") } }

    @ViewBuilder private func content(_ v: FriendList) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 34 * Metrics.scale) {
                #if os(tvOS)
                HStack(spacing: 30) {
                    Text(L("Друзья")).font(.onest(28, .bold)).foregroundStyle(Color.text1)
                    Spacer()
                    Button { adding = true } label: { Label(L("Добавить друга"), systemImage: "person.badge.plus") }.buttonStyle(GhostButtonStyle(compact: true))
                }
                .focusSection()
                #endif
                if let n = note(v) { Text(n).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2) }
                Rows(title: L("Хотят дружить"), items: v.incoming) { p in
                    Face(name: p.name, url: p.avatarUrl, note: Format.ago(p.since)) {
                        Button(L("Принять")) { answer(p, true) }.buttonStyle(PlayButtonStyle(compact: true)).disabled(busy)
                        Button(L("Отклонить")) { answer(p, false) }.buttonStyle(TextButtonStyle(quiet: true)).disabled(busy)
                    }
                }
                if v.isEmpty {
                    MessageView(symbol: "person.2", title: L("Пока нет друзей"), text: L("Друзья видят, кто что смотрит, советуют кино и\u{00A0}зовут посмотреть вместе."), action: (L("Добавить друга"), { adding = true })).frame(minHeight: 260 * Metrics.scale)
                }
                Rows(items: v.sorted) { f in friend(f) }
                Rows(title: L("Не на\u{00A0}этом сервере"), note: v.provider.map { L("Дружите через \($0), но\u{00A0}этот кинотеатр им не\u{00A0}открыт.") }, items: v.away) { p in
                    Face(name: p.name, url: p.avatarUrl) { Button(L("Убрать")) { parting = p }.buttonStyle(TextButtonStyle(quiet: true)) }
                }
                Rows(title: L("Ждём ответа"), items: v.outgoing) { p in
                    Face(name: p.name, url: p.avatarUrl, note: Format.ago(p.since)) { Button(L("Отозвать")) { drop(p.id) }.buttonStyle(TextButtonStyle(quiet: true)).disabled(busy) }
                }
                if let s = app.me?.settings {
                    VStack(alignment: .leading, spacing: 22 * Metrics.scale) {
                        choice("friendsSee", s.friendsSee ?? true, L("Друзья видят, что я\u{00A0}смотрю"), L("Что я\u{00A0}в\u{00A0}сети, что смотрю сейчас, мои просмотры и\u{00A0}что мне нравится."))
                        // Старый сервер о ней не знает: включать нечего
                        if let on = s.privateSession {
                            choice("privateSession", on, L("Приватная сессия"), L("Пока включена, друзья не\u{00A0}видят, что вы\u{00A0}смотрите. История и\u{00A0}«Продолжить» остаются."))
                        }
                    }
                }
            }
            .frame(maxWidth: 720 * Metrics.scale, alignment: .leading).padding(.horizontal, Metrics.pad).padding(.vertical, 16).frame(maxWidth: .infinity)
        }
        .tvEdges()
    }
    private func choice(_ key: String, _ on: Bool, _ name: String, _ note: String) -> some View {
        Toggle(isOn: Binding { on } set: { new in Task { await app.updateSettings(JSONBody([key: .bool(new)])) } }) {
            VStack(alignment: .leading, spacing: 3) {
                Text(name).font(.onest(15, .medium)).foregroundStyle(Color.text1)
                Text(note).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .tint(.amber)
        #if os(macOS)
        .toggleStyle(.switch)
        #endif
    }
    private func note(_ v: FriendList) -> String? {
        let name = v.provider ?? L("провайдер входа")
        return switch v.shared {
        case .login: L("Чтобы друзья были общими с\u{00A0}другими приложениями, войдите через \(name) на\u{00A0}сайте кинотеатра ещё раз и\u{00A0}разрешите доступ к\u{00A0}списку.")
        case .down: L("\(name) не\u{00A0}отвечает, показываем последнее, что знаем.")
        case .on, .off: nil
        }
    }
    private func friend(_ f: Friend) -> some View {
        HStack(spacing: 8 * Metrics.scale) {
            Button { open(.friend(f.id, name: f.name)) } label: {
                Face(name: f.name, url: f.avatarUrl, online: f.online, note: f.status, bright: f.watching != nil) { EmptyView() }
                    #if os(tvOS)
                    .padding(.horizontal, 20)
                    #endif
            }
            #if os(tvOS)
            .buttonStyle(TVRowStyle())
            #else
            .buttonStyle(PlainPress())
            #endif
            .accessibilityElement(children: .combine)
            if let room = f.watching?.roomId {
                Button(L("Присоединиться")) { Task { await app.join(room: room) } }.buttonStyle(GhostButtonStyle(compact: true)).accessibilityLabel(L("Присоединиться: \(f.name)"))
            }
        }
    }
    private func answer(_ p: FriendBrief, _ yes: Bool) {
        if !yes { return drop(p.id) }
        run {
            let _: FriendAnswer = try await $0.send("PUT", "/api/friends/\(p.id)", JSONBody([:]))
            app.say(L("Теперь вы\u{00A0}друзья: \(p.name)"))
        }
    }
    private func drop(_ id: String) { run { try await $0.call("DELETE", "/api/friends/\(id)") } }
    private func run(_ work: @escaping @MainActor (APIClient) async throws -> Void) {
        guard let api = app.api, !busy else { return }
        busy = true
        Task { do { try await work(api); await load() } catch { app.handle(error) }; busy = false }
    }
}

struct FriendScreen: View {
    let id: String
    let name: String
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @Environment(\.dismiss) private var dismiss
    @State private var page = Loader<FriendPage>()
    @State private var parting = false
    @State private var asked: Complaint?

    static func partNote(_ shared: SharedFriends?) -> String { (shared == .on ? L("Дружба закончится и\u{00A0}в\u{00A0}других приложениях. ") : "") + L("Уведомление об\u{00A0}этом не\u{00A0}придёт.") }

    var body: some View {
        Group {
            if let v = page.value { content(v) } else if let e = page.error {
                MessageView(symbol: "wifi.exclamationmark", title: L("Не загрузилось"), text: e, action: (L("Повторить"), { Task { await load() } }))
            } else { LoadingView() }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.page)
        #if !os(tvOS)
        .navigationTitle(page.value?.friend.name ?? name)
        #endif
        #if os(iOS) || os(visionOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .task { await load() }
        .complaints($asked) { _ in app.touch(); dismiss() }
        .confirmationDialog(L("Убрать из друзей: \(page.value?.friend.name ?? name)?"), isPresented: $parting, titleVisibility: .visible) {
            Button(L("Убрать"), role: .destructive) { Task { do { try await app.api?.call("DELETE", "/api/friends/\(id)"); dismiss() } catch { app.handle(error) } } }
            Button(L("Отмена"), role: .cancel) {}
        } message: { Text(Self.partNote(nil)) }
    }
    private func load() async { let id = id; await page.load(app) { try await $0.get("/api/friends/\(id)") } }

    private func content(_ v: FriendPage) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 32 * Metrics.scale) {
                VStack(alignment: .leading, spacing: 18 * Metrics.scale) {
                    HStack(spacing: 18 * Metrics.scale) {
                        FriendFace(name: v.friend.name, url: v.friend.avatarUrl, online: v.friend.online, size: 72)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(v.friend.name).font(.onest(26, .bold, relativeTo: .title)).foregroundStyle(Color.text1).lineLimit(2)
                            if let s = v.friend.status { Text(s).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2) }
                        }
                    }
                    HStack(spacing: 14 * Metrics.scale) {
                        if let w = v.friend.watching {
                            if let room = w.roomId { Button { Task { await app.join(room: room) } } label: { Label(L("Присоединиться"), systemImage: "person.2") }.buttonStyle(PlayButtonStyle()) } else {
                                Button(L("Что это")) { open(.title(w.title.id, card: w.title)) }.buttonStyle(GhostButtonStyle())
                            }
                        }
                        Button(L("Убрать из\u{00A0}друзей")) { parting = true }.buttonStyle(TextButtonStyle(quiet: true))
                        if app.me?.safety == true {
                            Menu { ComplaintItems(about: Complaint(userId: v.friend.id, name: v.friend.name), asked: $asked) } label: {
                                Image(systemName: "ellipsis").font(.system(size: 18 * Metrics.scale, weight: .medium)).frame(width: 44, height: 44).contentShape(.rect)
                                #if !os(tvOS)
                                    .foregroundStyle(Color.text1)
                                #endif
                            }
                            .personMenu().accessibilityLabel(L("Ещё")).help(L("Ещё"))
                        }
                    }
                }
                .padding(.horizontal, Metrics.pad)
                #if os(tvOS)
                // Во всю ширину: иначе пульт сверху проскакивает кнопки
                .frame(maxWidth: .infinity, alignment: .leading).focusSection()
                #endif
                if v.loved.isEmpty, v.recent.isEmpty {
                    MessageView(symbol: "film", title: v.open ? L("Здесь появится то, что посмотрит друг") : L("Просмотры скрыты")).frame(minHeight: 200 * Metrics.scale)
                }
                shelf(L("Понравилось"), v.loved)
                shelf(L("Недавние просмотры"), v.recent)
            }
            .padding(.vertical, 20)
        }
        .tvEdges()
    }
    @ViewBuilder private func shelf(_ title: String, _ list: [TitleCard]) -> some View {
        if !list.isEmpty { VStack(alignment: .leading, spacing: Metrics.scale > 1 ? 0 : 12) { ShelfHeader(title: title); ShelfRow { ForEach(list) { PosterCard(card: $0) } } } }
    }
}

/// Добавить друга: человек с этого сервера — по имени, любой другой — по ссылке.
private struct AddFriend: View {
    let link: String?
    let provider: String?
    @Environment(AppModel.self) private var app
    @State private var q = ""
    @State private var found: [FoundPerson]?
    @State private var busy = false

    var body: some View {
        Panel(title: L("Добавить друга"), tall: false) {
            VStack(alignment: .leading, spacing: 14 * Metrics.scale) {
                FieldLabel(L("Имя человека на\u{00A0}этом сервере"))
                InputField(label: L("Имя"), text: $q)
                    #if os(iOS) || os(visionOS)
                    .textInputAutocapitalization(.words)
                    #endif
                    .autocorrectionDisabled()
                if let found {
                    if found.isEmpty { Text(L("Никого с\u{00A0}таким именем нет")).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text3) }
                    Rows(items: found) { p in
                        Face(name: p.name, url: p.avatarUrl) {
                            switch p.relation {
                            case .friend: Text(L("Уже друзья")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                            case .outgoing: Text(L("Ждём ответа")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                            case .incoming: ask(p, L("Принять"))
                            case .none: ask(p, L("Дружить"))
                            }
                        }
                    }
                }
                byLink
            }
        }
        .task(id: q) {
            let text = q.trimmingCharacters(in: .whitespaces)
            guard text.count > 1 else { found = nil; return }
            guard (try? await Task.sleep(for: .milliseconds(250))) != nil else { return }
            await find(text)
        }
    }
    @ViewBuilder private var byLink: some View {
        if let link, let url = URL(string: link) {
            VStack(alignment: .leading, spacing: 10 * Metrics.scale) {
                FieldLabel(L("Кого здесь нет"))
                #if os(tvOS)
                Text(L("Отправьте личную ссылку со\u{00A0}страницы друзей на\u{00A0}сайте или в\u{00A0}телефоне.")).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2)
                #else
                Text(L("Отправьте ссылку: человек войдёт через \(provider ?? L("сайт")) и\u{00A0}станет вашим другом сразу во\u{00A0}всех приложениях.")).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2)
                ShareLink(item: url) { Label(L("Отправить ссылку"), systemImage: "square.and.arrow.up") }.buttonStyle(GhostButtonStyle())
                #endif
            }
            .padding(.top, 14 * Metrics.scale)
        }
    }
    private func ask(_ p: FoundPerson, _ title: String) -> some View {
        Button(title) {
            busy = true
            Task {
                do {
                    let r: FriendAnswer? = try await app.api?.send("PUT", "/api/friends/\(p.id)", JSONBody([:]))
                    app.say(r?.relation == .friend ? L("Теперь вы\u{00A0}друзья: \(p.name)") : L("Запрос отправлен: \(p.name)"))
                    await find(q)
                } catch { app.handle(error) }
                busy = false
            }
        }
        .buttonStyle(GhostButtonStyle(compact: true)).disabled(busy)
    }
    private func find(_ text: String) async {
        do { found = try await app.api?.get("/api/friends/search", ["q": text.trimmingCharacters(in: .whitespaces)]) } catch { app.handle(error) }
    }
}

/// «Посоветовать другу»: кому и пара слов.
struct AdviseSheet: View {
    let card: TitleCard
    @Environment(AppModel.self) private var app
    @State private var list = Loader<FriendList>()
    @State private var note = ""
    @State private var sent: Set<String> = []
    @State private var busy = false
    var body: some View {
        Panel(title: L("Посоветовать другу"), tall: false) {
            VStack(alignment: .leading, spacing: 14) {
                Text(card.title).font(.onest(19, .semibold, relativeTo: .title3)).foregroundStyle(Color.text1)
                if let friends = list.value?.friends.filter(\.here) {
                    if friends.isEmpty { Text(L("Пока некому советовать: добавьте друзей в\u{00A0}настройках.")).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2) } else {
                        InputField(label: L("Записка"), hint: L("Пара слов, если хочется"), text: $note, limit: 200)
                        Rows(items: friends) { f in
                            Face(name: f.name, url: f.avatarUrl, online: f.online) {
                                if sent.contains(f.id) { Label(L("Отправлено"), systemImage: "checkmark").font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text2) } else {
                                    Button(L("Отправить")) { send(f) }.buttonStyle(GhostButtonStyle(compact: true)).disabled(busy)
                                }
                            }
                        }
                    }
                } else if let e = list.error { Text(e).foregroundStyle(Color.text3) } else { ProgressView().frame(maxWidth: .infinity) }
            }
        }
        .task { await list.load(app) { try await $0.get("/api/friends") } }
    }
    private func send(_ f: Friend) {
        busy = true
        let text = note.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            do {
                try await app.api?.call("POST", "/api/friends/\(f.id)/advice", JSONBody(["titleId": .string(card.id)].merging(text.isEmpty ? [:] : ["note": .string(text)]) { $1 }))
                sent.insert(f.id)
            } catch { app.handle(error) }
            busy = false
        }
    }
}

/// Кто из друзей смотрел: одна тихая строка на странице тайтла.
struct TitleFriends: View {
    let model: TitleModel
    @Environment(\.open) private var open
    private var list: [TitleFriend] { model.friends }
    var body: some View {
        Group {
            if !list.isEmpty {
                #if os(tvOS)
                line
                #else
                Menu {
                    ForEach(list) { f in Button([f.name + ": " + f.status, f.score.map { L("оценка \($0)") }].compactMap(\.self).joined(separator: ", "), systemImage: symbol(f)) { open(.friend(f.id, name: f.name)) } }
                } label: { line }
                    .menuStyle(.button).buttonStyle(PlainPress())
                #endif
            }
        }
    }
    private var line: some View {
        let score = Score.friends(list)
        return HStack(spacing: 7 * Metrics.scale) {
            HStack(spacing: -7 * Metrics.scale) {
                ForEach(list.prefix(3)) { f in Avatar(name: f.name, url: f.avatarUrl, size: 20).padding(1.5 * Metrics.scale).background(.black, in: .circle) }
            }
            if let score {
                Text("\(Text(Format.rating(score.value)).fontWeight(.semibold).foregroundStyle(Color.text1)) \(score.name ?? L("друзья"))").monospacedDigit()
            } else { Text(TitleFriend.brief(list)) }
        }
        .foregroundStyle(Color.text2).lineLimit(1).frame(minHeight: 28 * Metrics.scale).contentShape(.rect)
        .accessibilityElement(children: .combine).accessibilityLabel(TitleFriend.line(list))
    }
    private func symbol(_ f: TitleFriend) -> String {
        if f.liked > 0 { return "hand.thumbsup" }
        if f.liked < 0 { return "hand.thumbsdown" }
        return switch f.state { case .planned: "bookmark"; case .watched: "checkmark.circle"; case .watching: "play.circle" }
    }
}

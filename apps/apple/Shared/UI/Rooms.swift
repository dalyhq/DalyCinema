import SwiftUI

extension View {
    /// Пока экран открыт, знаем, кто сейчас смотрит вместе.
    func watchesRooms() -> some View { modifier(RoomsWatch()) }
}
private struct RoomsWatch: ViewModifier {
    @Environment(AppModel.self) private var app
    @Environment(\.scenePhase) private var phase
    func body(content: Content) -> some View {
        content.task(id: [phase == .active, app.playerVisible]) {
            guard phase == .active, !app.playerVisible else { return }
            while !Task.isCancelled {
                await app.refreshRooms()
                try? await Task.sleep(for: .seconds(15))
            }
        }
    }
}

/// «Смотрят вместе»: открытые комнаты. На телевизоре это единственный вход, ссылку там не открыть.
struct RoomShelf: View {
    var onFocus: BackdropFocus?
    @Environment(AppModel.self) private var app
    var body: some View {
        if !app.rooms.isEmpty {
            VStack(alignment: .leading, spacing: Metrics.scale > 1 ? 0 : 12) {
                ShelfHeader(title: L("Смотрят вместе"))
                ShelfRow {
                    ForEach(app.rooms) { r in
                        let sub = [r.host.name, Format.people(r.people.count), r.episode.map { Format.episode(app.safe($0)) }].compactMap(\.self).joined(separator: " · ")
                        let hidden = r.episode.map(app.hides) ?? false
                        MediaCard(image: (hidden ? nil : r.episode?.still) ?? r.title.backdrop ?? r.title.poster, width: Metrics.still, aspect: 16 / 9, title: r.title.title, sub: sub,
                                  label: L("Присоединиться: \(r.title.title), \(sub)"), onFocus: { onFocus?(r.title.backdrop) }, action: { Task { await app.join(room: r.id) } }) {
                            ZStack {
                                Color.black.opacity(0.25)
                                Image(systemName: "person.2.fill").font(.system(size: 26 * Metrics.scale)).foregroundStyle(.white.opacity(0.92)).shadow(radius: 10)
                            }
                        }
                    }
                }
            }
        }
    }
}

/// На странице тайтла: кто-то уже смотрит его и зовёт.
struct JoinRoom: View {
    let titleId: String
    var wide = false
    @Environment(AppModel.self) private var app
    var body: some View {
        if let r = app.rooms.first(where: { $0.title.id == titleId }) {
            Button { Task { await app.join(room: r.id) } } label: {
                HStack(spacing: 10 * Metrics.scale) { Image(systemName: "person.2"); Text(L("Присоединиться: \(r.host.name)")) }
            }
            .buttonStyle(GhostButtonStyle(wide: wide)).accessibilityHint(L("\(r.host.name) зовёт смотреть вместе"))
        }
    }
}

/// Строка поверх видео: кого ждём или что связь прервалась.
struct RoomNote: View {
    let together: Together
    var text: String? {
        guard together.room != nil else { return nil }
        if !together.linked { return L("Связь прервалась, подключаемся…") }
        return together.waits.isEmpty ? nil : L("Ждём: \(together.waits.joined(separator: ", "))")
    }
    var body: some View {
        if let text {
            HStack(spacing: 10 * Metrics.scale) {
                ProgressView().tint(.white)
                Text(text).font(.onestFixed(14)).foregroundStyle(Color.text1).lineLimit(1)
            }
            .padding(.horizontal, 14 * Metrics.scale).frame(minHeight: 40 * Metrics.scale)
            .background(.black.opacity(0.72), in: .rect(cornerRadius: 10 * Metrics.scale))
            .accessibilityElement(children: .combine)
        }
    }
}

/// Кто в комнате, приглашение, чат и выход.
struct RoomPanel: View {
    let model: PlayerModel
    @Environment(AppModel.self) private var app
    @State private var busy = false
    @State private var closing = false
    @State private var copied = false
    @State private var inviting = false
    @State private var friends: [Friend] = []
    @State private var called: Set<String> = []
    @State private var asked: Complaint?

    /// Одно на все устройства; чего не выбирали, то включено
    private func own(_ key: String, _ value: KeyPath<TogetherSettings, Bool?>) -> Binding<Bool> {
        Binding { app.settings?.together?[keyPath: value] ?? true } set: { on in Task { await app.updateSettings(JSONBody(["together": .object([key: .bool(on)])])) } }
    }
    private var stickers: Binding<Bool> { own("stickers", \.stickers) }
    private var over: Binding<Bool> { own("chatOver", \.chatOver) }

    var body: some View {
        if let t = model.together {
            if let r = t.room { inside(t, r) } else { ProgressView().frame(maxWidth: .infinity).padding(.vertical, 40) }
        } else {
            VStack(alignment: .leading, spacing: 18 * Metrics.scale) {
                Text(L("По\u{00A0}ссылке откроется то же место. Пауза, перемотка и\u{00A0}скорость — общие для всех.")).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2)
                Button { busy = true; Task { await model.startRoom(); busy = false } } label: { Label(L("Смотреть вместе"), systemImage: "person.2") }
                    .buttonStyle(PlayButtonStyle(wide: Metrics.scale == 1)).disabled(busy)
            }
            .frame(maxWidth: 420, alignment: .leading)
        }
    }

    private func inside(_ t: Together, _ r: Room) -> some View {
        Group {
            #if os(tvOS)
            // Панель низкая и широкая, а писать с пульта неудобно: здесь люди, реакции и выход
            HStack(alignment: .top, spacing: 80) {
                VStack(alignment: .leading, spacing: 18) { ForEach(r.people) { member($0, r, named: true) } }
                VStack(alignment: .leading, spacing: 30) {
                    ChatView(together: t)
                    HStack(spacing: 30) {
                        Button(L("Смотреть отдельно")) { model.leaveRoom() }.buttonStyle(TextButtonStyle())
                        Button(stickers.wrappedValue ? L("Стикеры: да") : L("Стикеры: нет")) { stickers.wrappedValue.toggle() }.buttonStyle(TextButtonStyle(quiet: true))
                        Button(over.wrappedValue ? L("Чат поверх видео: да") : L("Чат поверх видео: нет")) { over.wrappedValue.toggle() }.buttonStyle(TextButtonStyle(quiet: true))
                        if t.isHost { Button(L("Закрыть для всех")) { closing = true }.buttonStyle(TextButtonStyle(quiet: true)).disabled(busy) }
                    }
                    .focusSection()
                }
            }
            #else
            VStack(alignment: .leading, spacing: 12) {
                top(t, r)
                if inviting { invite(r) }
                if !t.linked { Text(L("Связь прервалась, подключаемся…")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text2) }
                ChatView(together: t)
            }
            #endif
        }
        .complaints($asked) { t.drop($0) }
        .confirmationDialog(L("Закрыть комнату для всех?"), isPresented: $closing, titleVisibility: .visible) {
            Button(L("Закрыть для всех"), role: .destructive) { busy = true; Task { await model.closeRoom(); busy = false } }
            Button(L("Отмена"), role: .cancel) {}
        }
    }

    #if !os(tvOS)
    private func top(_ t: Together, _ r: Room) -> some View {
        HStack(spacing: 4) {
            ScrollView(.horizontal) { HStack(spacing: 14) { ForEach(r.people) { member($0, r, named: r.people.count < 3) } } }.scrollIndicators(.hidden).scrollBounceBehavior(.basedOnSize, axes: .horizontal)
            Button { withAnimation(.easeOut(duration: 0.2)) { inviting.toggle() } } label: { Image(systemName: "person.badge.plus").font(.system(size: 18, weight: .medium)).frame(width: 44, height: 44) }
                .buttonStyle(PlainPress()).foregroundStyle(inviting ? Color.amber : .text1).accessibilityLabel(L("Позвать")).help(L("Позвать"))
            Menu {
                Toggle(L("Чат поверх видео"), isOn: over)
                Toggle(L("Стикеры на экране"), isOn: stickers)
                Toggle(L("Звук стикеров"), isOn: own("stickerSound", \.stickerSound))
                Button(L("Смотреть отдельно"), systemImage: "rectangle.portrait.and.arrow.right") { model.leaveRoom() }
                if t.isHost { Button(L("Закрыть для всех"), systemImage: "xmark.circle", role: .destructive) { closing = true } }
            } label: { Image(systemName: "ellipsis").font(.system(size: 18, weight: .medium)).foregroundStyle(Color.text1).frame(width: 44, height: 44).contentShape(.rect) }
                .menuStyleQuiet().accessibilityLabel(L("Комната"))
        }
        // Только что открыли: следующее дело — позвать остальных
        .onAppear { if r.people.count < 2, t.isHost { inviting = true } }
        .onChange(of: r.people.count) { if $1 > 1, $0 < 2 { withAnimation(.easeOut(duration: 0.2)) { inviting = false } } }
    }

    private func invite(_ r: Room) -> some View {
        let free = friends.filter { f in !r.people.contains { $0.id == f.id } }
        return VStack(alignment: .leading, spacing: 10) {
            if !free.isEmpty {
                ScrollView {
                    VStack(spacing: 0) {
                        ForEach(free) { f in
                            HStack(spacing: 12) {
                                FriendFace(name: f.name, url: f.avatarUrl, online: f.online, size: 30)
                                Text(f.name).font(.onest(15, .medium)).foregroundStyle(Color.text1).lineLimit(1)
                                Spacer(minLength: 8)
                                if called.contains(f.id) { Label(L("Позвали"), systemImage: "checkmark").font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text2) } else {
                                    Button(L("Позвать")) { call(f, r) }.buttonStyle(TextButtonStyle()).disabled(busy).accessibilityLabel(L("Позвать: \(f.name)"))
                                }
                            }
                            .frame(minHeight: 46)
                        }
                    }
                }
                .frame(maxHeight: min(CGFloat(free.count) * 46, 162)).scrollBounceBehavior(.basedOnSize)
            }
            if let base = app.api?.base {
                let link = Invite.link(r, base: base)
                HStack(spacing: 10) {
                    ShareLink(item: link, subject: Text(r.title.title), message: Text(L("Смотрим вместе: \(r.title.title)"))) { Label(L("Отправить ссылку"), systemImage: "square.and.arrow.up") }.buttonStyle(GhostButtonStyle(compact: true))
                    Button { copy(link) } label: { Image(systemName: copied ? "checkmark" : "link") }.buttonStyle(GhostButtonStyle(compact: true)).accessibilityLabel(copied ? L("Ссылка скопирована") : L("Скопировать ссылку")).help(L("Скопировать ссылку"))
                }
            }
        }
        .padding(.bottom, 12).overlay(alignment: .bottom) { Rectangle().fill(Color.hair).frame(height: 1) }
        // Друзей может не быть, а ссылка есть всегда
        .task { if let l: FriendList = try? await app.api?.get("/api/friends") { friends = l.sorted.filter(\.here).sorted { $0.online && !$1.online } } }
    }
    private func call(_ f: Friend, _ r: Room) {
        busy = true
        Task {
            do { try await app.api?.call("POST", "/api/rooms/\(r.id)/invite", JSONBody(["userId": .string(f.id)])); called.insert(f.id) } catch { app.handle(error) }
            busy = false
        }
    }
    private func copy(_ link: URL) {
        #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(link.absoluteString, forType: .string)
        #else
        UIPasteboard.general.url = link
        #endif
        copied = true
        Task { try? await Task.sleep(for: .seconds(2)); copied = false }
    }
    #endif

    /// Нажатие на человека — единственный путь пожаловаться с телевизора: ленты сообщений там нет
    @ViewBuilder private func member(_ p: RoomPerson, _ r: Room, named: Bool) -> some View {
        if app.me?.safety == true, p.id != app.me?.id {
            Menu { ComplaintItems(about: Complaint(userId: p.id, name: p.name, roomId: r.id), asked: $asked) } label: { person(p, named: named, menu: true).contentShape(.rect) }.personMenu()
        } else { person(p, named: named) }
    }
    private func person(_ p: RoomPerson, named: Bool, menu: Bool = false) -> some View {
        // Кнопка на телевизоре в фокусе светлая: цвет имени выбирает она
        let own = menu && Metrics.scale > 1
        return HStack(spacing: 8 * Metrics.scale) {
            Avatar(name: p.name, url: p.avatarUrl, size: 28).opacity(p.ready ? 1 : 0.5)
            if named { Text(p.name).font(.onest(13, .medium, relativeTo: .footnote)).foregroundStyle(own ? AnyShapeStyle(.foreground) : AnyShapeStyle(p.ready ? Color.text2 : .text3)).lineLimit(1) }
            if !p.ready { ProgressView().controlSize(.small) }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(p.id == app.me?.id ? L("\(p.name), это вы") : p.name).accessibilityValue(p.ready ? L("на\u{00A0}месте") : L("загружается"))
    }
}

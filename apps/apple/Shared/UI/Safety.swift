import SwiftUI

/// Два пункта меню у чужого сообщения и у человека. Старый сервер такого не умеет — их нет.
struct ComplaintItems: View {
    let about: Complaint
    @Binding var asked: Complaint?
    @Environment(AppModel.self) private var app
    var body: some View {
        if app.me?.safety == true, about.userId != app.me?.id {
            Button(L("Пожаловаться…"), systemImage: "exclamationmark.bubble") { ask(.report) }
            Button(L("Заблокировать…"), systemImage: "nosign", role: .destructive) { ask(.block) }
        }
    }
    private func ask(_ act: Complaint.Act) {
        var c = about
        c.act = act
        asked = c
    }
}

extension View {
    func personMenu() -> some View {
        #if os(tvOS)
        buttonStyle(GhostButtonStyle(compact: true))
        #else
        menuStyleQuiet()
        #endif
    }
    /// Вопросы после выбора в меню. `blocked` — человека заблокировали: убрать его с экрана.
    func complaints(_ asked: Binding<Complaint?>, blocked: @escaping (String) -> Void) -> some View { modifier(ComplaintDialogs(asked: asked, blocked: blocked)) }

    #if !os(tvOS)
    /// Долгое нажатие на чужое сообщение открывает меню, на остальных текст по-прежнему выделяется.
    @ViewBuilder func lineMenu(_ on: Bool, @ViewBuilder _ items: () -> some View) -> some View {
        if on { contextMenu(menuItems: items) } else { textSelection(.enabled) }
    }
    #endif
}

private struct ComplaintDialogs: ViewModifier {
    @Binding var asked: Complaint?
    let blocked: (String) -> Void
    @Environment(AppModel.self) private var app

    func body(content: Content) -> some View {
        content
            .confirmationDialog(L("Пожаловаться: \(asked?.name ?? "")"), isPresented: shown(.report), titleVisibility: .visible, presenting: asked) { c in
                ForEach(Complaint.Reason.allCases, id: \.self) { r in Button(r.name) { report(c, r) } }
                Button(L("Отмена"), role: .cancel) {}
            } message: { _ in Text(L("Жалобу увидит администратор сервера.")) }
            .confirmationDialog(L("Заблокировать: \(asked?.name ?? "")?"), isPresented: shown(.block), titleVisibility: .visible, presenting: asked) { c in
                Button(L("Заблокировать"), role: .destructive) { block(c) }
                Button(L("Отмена"), role: .cancel) {}
            } message: { _ in
                Text(L("Вы\u{00A0}не\u{00A0}увидите его сообщений, а\u{00A0}он не\u{00A0}сможет дружить и\u{00A0}звать вас. Вернуть можно в\u{00A0}настройках аккаунта."))
            }
    }
    private func shown(_ act: Complaint.Act) -> Binding<Bool> { Binding { asked?.act == act } set: { if !$0 { asked = nil } } }

    private func report(_ c: Complaint, _ reason: Complaint.Reason) {
        Task { do { try await app.api?.call("POST", "/api/reports", c.body(reason)); app.say(L("Жалоба отправлена администратору")) } catch { app.handle(error) } }
    }
    private func block(_ c: Complaint) {
        Task {
            do {
                try await app.api?.call("PUT", "/api/blocks/\(c.userId)")
                app.say(L("Заблокировано: \(c.name)"))
                blocked(c.userId)
            } catch { app.handle(error) }
        }
    }
}

/// Настройки → Аккаунт → «Заблокированные».
struct BlockedScreen: View {
    @Environment(AppModel.self) private var app
    @State private var list = Loader<[Blocked]>()
    @State private var busy = false

    var body: some View {
        Loadable(loader: list, retry: { Task { await load() } }) { people in
            if people.isEmpty {
                MessageView(symbol: "nosign", title: L("Вы\u{00A0}никого не\u{00A0}заблокировали"))
                #if os(tvOS)
                    // Без фокуса на экране «Назад» закрывает приложение
                    .focusable()
                #endif
            } else {
                Form {
                    #if os(tvOS)
                    Section(L("Заблокированные")) { ForEach(people, content: row) }
                    #else
                    Section { ForEach(people, content: row) }.quietRows()
                    #endif
                }
                .quietForm(L("Заблокированные"))
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.page)
        #if !os(tvOS)
        .navigationTitle(L("Заблокированные"))
        #endif
        .task { await load() }
    }
    @ViewBuilder private func row(_ p: Blocked) -> some View {
        #if os(tvOS)
        // Фокус держит вся строка: цвет букв на светлом выбирает система
        Button { restore(p) } label: {
            HStack(spacing: 28) { Avatar(name: p.name, url: p.avatarUrl); Text(p.name).lineLimit(1); Spacer(); Text(L("Вернуть")).opacity(0.6) }
        }
        .tint(.primary).disabled(busy).accessibilityLabel(L("Вернуть: \(p.name)"))
        #else
        HStack(spacing: 14) {
            Avatar(name: p.name, url: p.avatarUrl)
            Text(p.name).foregroundStyle(Color.text1).lineLimit(1)
            Spacer(minLength: 8)
            Button(L("Вернуть")) { restore(p) }.foregroundStyle(Color.text2).buttonStyle(.borderless).disabled(busy).accessibilityLabel(L("Вернуть: \(p.name)"))
        }
        #endif
    }
    private func load() async { await list.load(app) { try await $0.get("/api/blocks") } }
    private func restore(_ p: Blocked) {
        busy = true
        Task {
            do { try await app.api?.call("DELETE", "/api/blocks/\(p.id)"); list.mutate { $0.removeAll { $0.id == p.id } } } catch { app.handle(error) }
            busy = false
        }
    }
}

import SwiftUI

/// Колокольчик в шапке: точка — есть непрочитанное.
struct NoticeBell: View {
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    var body: some View {
        Button { open(.notices) } label: {
            Image(systemName: "bell").overlay(alignment: .topTrailing) {
                if app.inbox.unread > 0 { Circle().fill(Color.amber).frame(width: 8, height: 8).offset(x: 2, y: -1) }
            }
        }
        .barTint()
        .accessibilityLabel(L("Уведомления")).accessibilityValue(app.inbox.unread > 0 ? L("\(app.inbox.unread) новых") : "")
    }
}

struct NoticesScreen: View {
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @Environment(\.openURL) private var openURL
    private var inbox: Inbox { app.inbox }

    var body: some View {
        Group {
            if let list = inbox.items {
                if list.isEmpty { MessageView(symbol: "bell", title: L("Новостей пока нет")) } else {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            #if os(tvOS)
                            HStack(spacing: 30) {
                                Text(L("Уведомления")).font(.onest(28, .bold)).foregroundStyle(Color.text1)
                                Spacer()
                                if inbox.unread > 0 { readAll.buttonStyle(GhostButtonStyle(compact: true)) }
                            }
                            .padding(.bottom, 24).focusSection()
                            #endif
                            ForEach(list) { n in NoticeRow(notice: n) { go(n) } }
                        }
                        .frame(maxWidth: 720 * Metrics.scale, alignment: .leading).padding(.horizontal, Metrics.pad).padding(.vertical, 12).frame(maxWidth: .infinity)
                    }
                    .tvEdges()
                }
            } else if let e = inbox.error {
                MessageView(symbol: "wifi.exclamationmark", title: L("Не загрузилось"), text: e, action: (L("Повторить"), { Task { await inbox.refresh(app) } }))
            } else { LoadingView() }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.page)
        #if !os(tvOS)
        .navigationTitle(L("Уведомления"))
        .refreshable { await inbox.refresh(app) }
        .toolbar { if inbox.unread > 0 { ToolbarItem(placement: .primaryAction) { readAll.barTint() } } }
        #endif
        .task { await inbox.refresh(app) }
    }
    private var readAll: some View { Button(L("Прочитать все")) { Task { await inbox.read(app) } } }

    private func go(_ n: Notice) {
        Task { await inbox.read(app, [n.id]) }
        if let r = app.route(n.href, n.kind) { return open(r) }
        if n.kind == .invite { return }
        #if os(tvOS)
        app.say(L("Это настраивают на\u{00A0}сайте"))
        #else
        // Чужой адрес с сервера никуда не ведёт
        if n.href.hasPrefix("/"), !n.href.hasPrefix("//"), let u = app.api?.resolve(n.href) { openURL(u) }
        #endif
    }
}

private struct NoticeRow: View {
    let notice: Notice
    let action: () -> Void
    private var symbol: String {
        switch notice.kind {
        case .episode: "play.circle"
        case .available: "checkmark.circle"
        case .request: "hand.raised"
        case .approved: "hand.thumbsup"
        case .declined: "xmark.circle"
        case .problem: "exclamationmark.circle"
        case .friend: "person.badge.plus"
        case .invite: "person.2"
        case .advice: "paperplane"
        case .released: "film"
        case .unknown: "bell"
        }
    }
    var body: some View {
        let s = Metrics.scale
        Button(action: action) {
            HStack(alignment: .top, spacing: 14 * s) {
                Group {
                    if let i = notice.image { RemoteImage(path: i, width: 44 * s) } else {
                        Color.ink2.overlay { Image(systemName: symbol).font(.system(size: 20 * s)).foregroundStyle(Color.text2) }
                    }
                }
                .frame(width: 44 * s, height: 62 * s).clipShape(.rect(cornerRadius: 4 * s))
                VStack(alignment: .leading, spacing: 3 * s) {
                    Text(notice.title).font(.onest(15, .semibold)).foregroundStyle(notice.read ? Color.text2 : .text1)
                    Text(notice.text).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2)
                    Text(Format.ago(notice.at)).font(.onest(12, relativeTo: .caption)).foregroundStyle(Color.text3)
                }
                .multilineTextAlignment(.leading)
                Spacer(minLength: 0)
                if !notice.read { Circle().fill(Color.amber).frame(width: 8 * s, height: 8 * s).padding(.top, 6 * s) }
            }
            .padding(.vertical, 12 * s)
            #if os(tvOS)
            .padding(.horizontal, 20)
            #endif
        }
        #if os(tvOS)
        .buttonStyle(TVRowStyle())
        #else
        .buttonStyle(PlainPress())
        .overlay(alignment: .bottom) { Rectangle().fill(Color.hair).frame(height: 1) }
        #endif
        .accessibilityElement(children: .combine).accessibilityValue(notice.read ? "" : L("новое"))
    }
}

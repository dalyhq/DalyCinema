import SwiftUI

/// Скачанное на устройство. `alone` — сервера нет, и кроме этого экрана показать нечего.
struct DownloadsScreen: View {
    var alone = false
    @Environment(AppModel.self) private var app
    @State private var clearing = false
    @State private var retrying = false

    var body: some View {
        @Bindable var store = app.downloads
        Group {
            if store.items.isEmpty {
                MessageView(symbol: "arrow.down.to.line", title: L("Здесь будет скачанное"), text: L("Кнопка «Скачать»\u{00A0}— на\u{00A0}странице фильма и\u{00A0}у\u{00A0}каждой серии. Смотреть можно и\u{00A0}без сети."))
            } else {
                List {
                    if alone { lost.plainRow() }
                    ForEach(Offline.groups(store.items)) { g in
                        if g.items.first?.episode != nil { header(g).plainRow() }
                        ForEach(g.items) { d in
                            DownloadRow(item: d, season: season(g) == nil).plainRow()
                                .swipeActions { Button(L("Удалить"), role: .destructive) { store.remove([d.id]) } }
                        }
                    }
                    VStack(alignment: .leading, spacing: 0) {
                        #if os(iOS) || os(visionOS)
                        Toggle(L("Качать только по\u{00A0}Wi-Fi"), isOn: $store.wifiOnly).frame(minHeight: 52)
                        #endif
                        Toggle(L("Удалять просмотренное"), isOn: $store.dropWatched).frame(minHeight: 52)
                        HStack {
                            Text(space).foregroundStyle(Color.text3)
                            Spacer()
                            Button(L("Удалить всё")) { clearing = true }.buttonStyle(TextButtonStyle(quiet: true))
                        }
                        .font(.onest(13, relativeTo: .footnote))
                    }
                    .font(.onest(15)).tint(.amber).padding(.top, 20).plainRow()
                }
                .listStyle(.plain).scrollContentBackground(.hidden)
                .frame(maxWidth: 900).frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .foregroundStyle(Color.text1)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.page)
        .navigationTitle(L("Загрузки"))
        .confirmationDialog(L("Удалить всё скачанное?"), isPresented: $clearing, titleVisibility: .visible) {
            Button(L("Удалить"), role: .destructive) { store.remove(store.items.map(\.id)) }
        }
    }

    private var space: String {
        [L("Занято \(Format.size(app.downloads.usedBytes))"), app.downloads.freeBytes.map { L("свободно \(Format.size($0))") }].compactMap(\.self).joined(separator: " · ")
    }
    private var lost: some View {
        HStack(spacing: 10) {
            Image(systemName: "wifi.slash")
            Text(L("Нет связи с\u{00A0}сервером"))
            Spacer(minLength: 8)
            Button(L("Повторить")) { retrying = true; Task { await app.launch(); retrying = false } }.buttonStyle(TextButtonStyle()).disabled(retrying)
        }
        .font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2)
    }
    /// Единственный сезон называем один раз, а не у каждой серии
    private func season(_ g: Offline.Group) -> Int? {
        let all = Set(g.items.compactMap { $0.episode?.season })
        return all.count == 1 ? all.first : nil
    }
    private func header(_ g: Offline.Group) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(g.card.title).font(.onest(18, .semibold, relativeTo: .headline)).accessibilityAddTraits(.isHeader)
            Spacer(minLength: 12)
            Text([season(g).map { L("\($0) сезон") }, Format.episodes(g.items.count)].compactMap(\.self).joined(separator: " · ")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
        }
        .padding(.top, 14)
        .contextMenu { Button(L("Удалить все серии"), systemImage: "trash", role: .destructive) { app.downloads.remove(g.items.map(\.id)) } }
    }
}

private extension View {
    func plainRow() -> some View {
        #if os(visionOS)
        let side = CGFloat(0)   // поле у края списка система добавляет сама
        #else
        let side = Metrics.pad
        #endif
        return listRowBackground(Color.clear).listRowSeparator(.hidden).listRowInsets(EdgeInsets(top: 4, leading: side, bottom: 4, trailing: side))
    }
}

private struct DownloadRow: View {
    let item: SavedVideo
    let season: Bool
    @Environment(AppModel.self) private var app
    var body: some View {
        HStack(spacing: 4) {
            Button { app.play(PlaybackRequest(titleId: item.card.id, episodeId: item.episode?.id)) } label: {
                HStack(spacing: 14) {
                    picture
                    VStack(alignment: .leading, spacing: 4) {
                        Text(name).font(.onest(15, .semibold)).foregroundStyle(item.watched && item.positionMs == 0 ? Color.text2 : .text1).lineLimit(2)
                        Text(Offline.status(item, held: app.downloads.held)).font(.onest(12, relativeTo: .caption)).monospacedDigit().foregroundStyle(Color.text3).lineLimit(3)
                    }
                    Spacer(minLength: 0)
                }
                .padding(.vertical, 6).contentShape(.rect)
            }
            .buttonStyle(PlainPress()).disabled(item.state != .done)
            .accessibilityElement(children: .combine).accessibilityAddTraits(.isButton)
            DownloadMark(card: item.card, episode: item.episode)
        }
    }
    private var name: String {
        guard let e = item.episode else { return item.card.title }
        let safe = app.settings?.noSpoilers == true && e.unseen && !item.watched && item.positionMs == 0 ? e.bare : e
        return (season ? "S\(e.season) · " : "") + Format.heading(safe)
    }
    private var picture: some View {
        let film = item.episode == nil
        let w: CGFloat = film ? 64 : 128, h: CGFloat = film ? 96 : 72
        return RemoteImage(path: app.downloads.picture(item), width: w).frame(width: w, height: h).veiled(item.episode.map { app.settings?.noSpoilers == true && $0.unseen && item.positionMs == 0 } ?? false)
            .overlay {
                if item.state == .done { Image(systemName: "play.fill").font(.system(size: 18)).foregroundStyle(.white).shadow(radius: 6) }
                if item.progress > 0 { ProgressLine(value: item.progress).padding(6).frame(maxHeight: .infinity, alignment: .bottom) }
            }
            .clipShape(.rect(cornerRadius: Metrics.radius))
    }
}

/// Значок загрузки у серии и в списке: нажали — скачать, а у начатой — что с ней сделать.
struct DownloadMark: View {
    let card: TitleCard
    var episode: Episode?
    @Environment(AppModel.self) private var app
    @State private var asking = false
    var body: some View {
        if let d = app.downloads.item(card.id, episode?.id) {
            Menu { DownloadMenu(id: d.id, state: d.state) } label: {
                DownloadRing(item: d).frame(width: 44, height: 44).contentShape(.rect).accessibilityLabel(Offline.status(d, held: app.downloads.held))
            }
            .menuStyleQuiet().tint(.text1)
        } else {
            Button { asking = true } label: { Image(systemName: "arrow.down.to.line").font(.system(size: 16, weight: .medium)).foregroundStyle(Color.text2).frame(width: 44, height: 44).contentShape(.rect) }
                .buttonStyle(PlainPress()).accessibilityLabel(episode.map { L("Скачать серию \($0.number)") } ?? L("Скачать"))
                .sheet(isPresented: $asking) { DownloadSheet(card: card, episode: episode) }
        }
    }
}

/// Только состояние, без хода загрузки: иначе открытое меню перестраивалось бы на каждый процент.
private struct DownloadMenu: View {
    let id: SavedVideo.ID
    let state: SavedVideo.State
    @Environment(AppModel.self) private var app
    var body: some View {
        let store = app.downloads
        switch state {
        case .done: EmptyView()
        case .paused, .failed: Button(state == .paused ? L("Продолжить") : L("Попробовать снова"), systemImage: "arrow.clockwise") { store.resume(id) }
        case .waiting, .preparing, .loading: Button(L("Пауза"), systemImage: "pause") { store.pause(id) }
        }
        Button(state == .done ? L("Удалить с\u{00A0}устройства") : L("Отменить"), systemImage: state == .done ? "trash" : "xmark", role: .destructive) { store.remove([id]) }
    }
}

private struct DownloadRing: View {
    let item: SavedVideo
    var body: some View {
        switch item.state {
        case .done: Image(systemName: "checkmark.circle.fill").font(.system(size: 18)).foregroundStyle(Color.text2)
        case .failed: Image(systemName: "exclamationmark.circle").font(.system(size: 18)).foregroundStyle(Color.text1)
        case .waiting, .preparing, .loading, .paused:
            ZStack {
                Circle().stroke(Color.fill3, lineWidth: 2.5)
                Circle().trim(from: 0, to: item.fraction).stroke(Color.amber, style: .init(lineWidth: 2.5, lineCap: .round)).rotationEffect(.degrees(-90))
                Image(systemName: item.state == .paused ? "pause.fill" : "arrow.down").font(.system(size: 9, weight: .bold)).foregroundStyle(Color.text1)
            }
            .frame(width: 22, height: 22)
            .animation(.easeOut(duration: 0.24), value: item.fraction)
        }
    }
}

/// «Скачать» среди главных действий страницы.
struct DownloadAction: View {
    let model: TitleModel
    let card: TitleCard
    let compact: Bool
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @State private var asking = false
    private var film: SavedVideo? { card.kind == .movie ? app.downloads.item(card.id, nil) : nil }
    var body: some View {
        Group {
            if let film { Menu { DownloadMenu(id: film.id, state: film.state) } label: { label(film) }.menuStyleQuiet().tint(.text1) } else {
                Button { if full { open(.downloads) } else { asking = true } } label: { label(nil) }.buttonStyle(PlainPress())
            }
        }
        .sheet(isPresented: $asking) { DownloadSheet(card: card, episode: episode, season: season) }
    }
    private var season: [Episode] { model.season.flatMap { model.episodes[$0] } ?? [] }
    /// Серия, на которой остановились, а если она уже здесь — следующая за ней
    private var episode: Episode? {
        let list = season.filter(\.available), at = list.firstIndex { $0.id == model.value?.rest.target?.episodeId } ?? 0
        return (list[at...] + list[..<at]).first { app.downloads.item(card.id, $0.id) == nil }
    }
    /// Сезон скачан целиком: дальше — к скачанному
    private var full: Bool { card.kind != .movie && !season.isEmpty && episode == nil }
    private func text(_ d: SavedVideo?) -> String {
        switch d?.state { case nil: full ? L("Загрузки") : L("Скачать"); case .done: L("Скачано"); case .failed: L("Не\u{00A0}вышло"); case .paused: L("Пауза"); default: L("Качается") }
    }
    @ViewBuilder private func label(_ d: SavedVideo?) -> some View {
        let icon = Group { if let d { DownloadRing(item: d) } else { Image(systemName: "arrow.down.to.line").font(.system(size: compact ? 21 : 18, weight: .medium)) } }
        if compact {
            VStack(spacing: 5) { icon.frame(height: 24); Text(text(d)).font(.onest(12, .medium, relativeTo: .caption)).foregroundStyle(Color.text2).lineLimit(1).minimumScaleFactor(0.8) }
                .foregroundStyle(Color.text1).frame(maxWidth: .infinity, minHeight: 56).contentShape(.rect)
        } else {
            icon.foregroundStyle(Color.text1).frame(width: 50, height: 50).background(Color.fill2, in: .circle).contentShape(.circle).help(text(d)).accessibilityElement().accessibilityLabel(text(d))
        }
    }
}

/// Качество и озвучка перед скачиванием: уже отмечены обычные.
private struct DownloadSheet: View {
    let card: TitleCard
    let episode: Episode?
    /// Пусто — только эта серия
    var season: [Episode] = []
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var options = Loader<OfflineOptions>()
    @State private var whole = false
    @State private var quality: Quality?
    @State private var audio: String?

    private var left: [Episode] { season.filter { $0.available && app.downloads.item(card.id, $0.id) == nil } }
    private var many: Bool { whole && left.count > 0 }

    var body: some View {
        Group {
            if let o = options.value { ScrollView { list(o).padding(20) }.pinned { go(o) } } else if let e = options.error {
                MessageView(symbol: "arrow.down.to.line", title: L("Скачать пока нельзя"), text: e)
            } else { ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity) }
        }
        .sheetFrame(episode.flatMap { left.count > 1 ? nil : L("Серия \($0.number)") } ?? card.title) { dismiss() }
        #if os(macOS)
        .frame(width: 440, height: 520)
        #else
        .presentationDetents([.medium, .large])
        #endif
        .task {
            let order = OfflineOrder(titleId: card.id, episodeId: episode?.id, caps: Caps.current())
            await options.load(app) { try await $0.send("POST", "/api/offline/options", order, timeout: APIClient.patient) }
            guard let o = options.value else { return }
            audio = o.audioTrackId
            let usual = UserDefaults.standard.string(forKey: Self.usual).flatMap(Quality.init) ?? app.me?.settings.quality
            quality = o.qualities.first { $0.quality == usual }?.quality ?? o.qualities.first?.quality
        }
    }
    private static let usual = "offlineQuality"

    private func list(_ o: OfflineOptions) -> some View {
        VStack(alignment: .leading, spacing: 24) {
            if let e = episode, left.count > 1 {
                part(L("Что")) {
                    OptionRow(name: Format.heading(app.safe(e)), selected: !whole) { whole = false }
                    OptionRow(name: L("Весь сезон"), meta: Format.episodes(left.count), selected: whole) { whole = true }
                }
            }
            part(L("Качество")) {
                ForEach(o.qualities, id: \.quality) { q in
                    OptionRow(name: q.quality == .original ? L("Исходное, \(q.height)p") : Format.quality(q.quality), meta: "≈\(Format.nb)\(Format.size(q.sizeBytes))", selected: q.quality == quality) { quality = q.quality }
                }
            }
            if o.audio.count > 1 {
                part(L("Озвучка")) {
                    ForEach(o.audio) { a in OptionRow(name: Format.audioName(a), meta: Format.audioMeta(a), selected: a.id == audio) { audio = a.id } }
                }
            }
        }
    }
    private func part(_ title: String, @ViewBuilder _ rows: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title).font(.onest(15, .semibold)).foregroundStyle(Color.text1).padding(.bottom, 8).accessibilityAddTraits(.isHeader)
            rows()
        }
    }
    private func go(_ o: OfflineOptions) -> some View {
        let bytes = (o.qualities.first { $0.quality == quality }?.sizeBytes ?? 0) * (many ? left.count : 1)
        return Button {
            guard let quality else { return }
            UserDefaults.standard.set(quality.rawValue, forKey: Self.usual)
            app.downloads.add(card, many ? left : [episode], quality: quality, audio: audio)
            dismiss()
        } label: { Text("\(many ? L("Скачать \(Format.episodes(left.count))") : L("Скачать")) · ≈\(Format.nb)\(Format.size(bytes))") }
            .buttonStyle(PlayButtonStyle(wide: true)).disabled(quality == nil)
            .padding(.horizontal, 20).padding(.vertical, 12).background(Color.ink1)
    }
}

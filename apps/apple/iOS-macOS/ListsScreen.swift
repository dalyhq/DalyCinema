import SwiftUI
import UniformTypeIdentifiers

/// Списки человека туда и обратно: файл других сервисов или прежнего сервера — сюда, своё — в файл.
/// Читает и переносит сервер, поэтому экран можно закрыть.
struct ListsScreen: View {
    @Environment(AppModel.self) private var app
    @State private var counts: ListExport?
    @State private var job: ListImport?
    @State private var loaded = false
    @State private var name = ""
    @State private var picking = false
    @State private var file: ListFile?
    @State private var saving = false
    @State private var busy = false
    @State private var problem: String?

    /// Файл списка на сервере не больше
    private static let most = 10 << 20

    var body: some View {
        Form {
            Group { if let job { state(job) } else if loaded { choose } }.quietRows()
        }
        .quietForm(L("Импорт и экспорт"))
        .overlay { if !loaded, problem == nil { ProgressView() } }
        .task { await load() }
        // Пока сервер занят, спрашиваем, как дела
        .task(id: job?.going) {
            while job?.going == true {
                do { try await Task.sleep(for: .milliseconds(1200)) } catch { return }
                await reload()
            }
        }
        .fileImporter(isPresented: $picking, allowedContentTypes: [.json, .xml, .commaSeparatedText, .zip, .gzip, .text]) { r in
            if case .success(let url) = r { send(url) }
        }
        .fileExporter(isPresented: $saving, document: file, contentType: file?.kind.type ?? .json, defaultFilename: file?.name) { r in
            file = nil
            if case .failure(let e) = r { problem = e.localizedDescription } else { app.say(L("Сохранили")) }
        }
        .dropDestination(for: URL.self) { urls, _ in
            guard let u = urls.first, loaded, job == nil, !busy else { return false }
            send(u)
            return true
        }
    }

    // MARK: Выбрать

    @ViewBuilder private var choose: some View {
        Section(L("Импорт")) {
            Button { picking = true } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(L("Выбрать файл"))
                    Text(L("DalyCinema, Letterboxd, IMDb, MyAnimeList или\u{00A0}Shikimori")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                }
                .whole()
            }
            .foregroundStyle(Color.text1).disabled(busy).lineAction()
            if app.me?.features?.catalogs != false {
                HStack(spacing: 10) {
                    TextField(L("Имя на\u{00A0}AniList"), text: $name, prompt: Text(L("Или имя на\u{00A0}AniList")).foregroundStyle(Color.text3)).textFieldStyle(.plain).labelsHidden().plainInput().onSubmit(find)
                    Button(L("Найти"), action: find).buttonStyle(TextButtonStyle()).disabled(busy || word.isEmpty)
                }
            }
            if let problem { Text(problem).foregroundStyle(.red).whole() }
        }
        if let counts {
            Section(L("Экспорт")) {
                ForEach(ListKind.allCases, id: \.self) { k in
                    let n = counts[k]
                    Button { save(k) } label: {
                        HStack(spacing: 12) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(k.title)
                                Text(k.note).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                            }
                            Spacer(minLength: 8)
                            Text(n > 0 ? String(n) : L("пусто")).font(.onest(14, relativeTo: .subheadline)).monospacedDigit().foregroundStyle(Color.text3)
                            if n > 0 { Image(systemName: "arrow.down.to.line").font(.system(size: 14)).foregroundStyle(Color.text3).accessibilityHidden(true) }
                        }
                        .contentShape(.rect)
                    }
                    .foregroundStyle(Color.text1).lineAction().disabled(busy || n == 0).opacity(n == 0 ? 0.5 : 1)
                    .accessibilityElement(children: .combine)
                }
            }
        }
    }

    // MARK: Ход и итог

    private func state(_ j: ListImport) -> some View {
        Section(j.from) {
            switch j.state {
            case .reading, .running, .unknown:
                VStack(alignment: .leading, spacing: 10) {
                    Text(j.state == .running ? L("Переносим") : L("Читаем список и\u{00A0}ищем тайтлы"))
                    ProgressView(value: j.share).tint(.text1)
                    HStack {
                        Text(L("Экран можно закрыть, мы\u{00A0}продолжим."))
                        Spacer(minLength: 8)
                        if j.total > 0 { Text(L("\(j.done) из\u{00A0}\(j.total)")).monospacedDigit() }
                    }
                    .font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                }
            case .failed: Text((j.error ?? L("Не\u{00A0}получилось")).sentence).foregroundStyle(.red).whole()
            case .ready:
                Text(j.same ? L("Всё это у\u{00A0}вас уже есть") : L("Нашли тайтлов: \(j.total)")).fontWeight(.semibold).whole()
                if !j.same {
                    ForEach(j.found, id: \.name) { LabeledContent($0.name, value: String($0.count)).monospacedDigit() }
                    if j.known > 0 { note(L("Уже есть у\u{00A0}вас: \(j.known). Их импорт не\u{00A0}изменит.")) }
                }
            case .done:
                Text(L("Перенесли тайтлов: \(j.result?.moved ?? 0)")).fontWeight(.semibold).whole()
                if let n = j.result?.kept, n > 0 { note(L("Оставили как у\u{00A0}вас: \(n)")) }
                if let n = j.result?.lost, n > 0 { note(L("Просмотров серий, которых здесь нет: \(n)")) }
            }
            if [.ready, .done].contains(j.state), !j.missing.isEmpty {
                DisclosureGroup(L("Не\u{00A0}нашли: \(j.missing.count)")) {
                    ForEach(Array(j.missing.enumerated()), id: \.offset) { Text($0.element).foregroundStyle(Color.text2).whole() }
                }
            }
            if let problem { Text(problem).foregroundStyle(.red).whole() }
            if j.state == .ready, !j.same, j.total > 0 {
                Button(L("Перенести")) { act { try await $0.call("POST", "/api/lists/import/start") } }
                    .buttonStyle(PlayButtonStyle(wide: true)).frame(maxWidth: 520).disabled(busy).listRowSeparator(.hidden)
            }
            Button(j.going ? L("Остановить") : L("Другой список")) { act { try await $0.call("DELETE", "/api/lists/import") } }
                .foregroundStyle(Color.text2).lineAction().disabled(busy)
        }
    }
    private func note(_ s: String) -> some View { Text(s).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text3).whole() }

    // MARK: Сервер

    private var word: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }
    private func find() {
        guard !word.isEmpty else { return }
        act { [word] in try await $0.call("POST", "/api/lists/import", JSONBody(["name": .string(word)])) }
    }
    private func send(_ url: URL) {
        let opened = url.startAccessingSecurityScopedResource()
        defer { if opened { url.stopAccessingSecurityScopedResource() } }
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0
        guard size <= Self.most else { problem = L("Файл списка — не\u{00A0}больше 10\u{00A0}МБ"); return }
        guard let data = try? Data(contentsOf: url) else { problem = L("Файл не\u{00A0}прочитался"); return }
        let name = url.lastPathComponent
        act { try await $0.put("/api/lists/import/file", data, ["name": name]) }
    }
    private func save(_ k: ListKind) {
        run { api in
            file = ListFile(data: try await api.data("/api/lists/export/\(k.rawValue)"), kind: k)
            saving = true
        }
    }
    private func act(_ work: @escaping (APIClient) async throws -> Void) {
        run { api in
            try await work(api)
            job = try await api.get("/api/lists/import")
        }
    }
    private func run(_ work: @escaping (APIClient) async throws -> Void) {
        guard !busy, let api = app.api else { return }
        (busy, problem) = (true, nil)
        Task {
            defer { busy = false }
            do { try await work(api) } catch is CancellationError {} catch APIError.unauthorized { app.handle(APIError.unauthorized) } catch { problem = error.localizedDescription }
        }
    }
    private func load() async {
        guard let api = app.api else { return }
        do {
            counts = try await api.get("/api/lists/export")
            job = try await api.get("/api/lists/import")
        } catch is CancellationError { return } catch { problem = error.localizedDescription }
        loaded = true
    }
    /// Один неудачный вопрос хода не прерывает: спросим снова
    private func reload() async {
        guard let api = app.api else { return }
        let next: ListImport?
        do { next = try await api.get("/api/lists/import") } catch { return }
        let was = job?.state
        job = next
        guard next?.state == .done, was != .done else { return }
        app.touch()
        counts = (try? await api.get("/api/lists/export")) ?? counts
    }
}

/// Файл, который человек сохраняет, куда хочет.
private struct ListFile: FileDocument {
    static let readableContentTypes: [UTType] = [.json, .xml, .commaSeparatedText]
    let data: Data
    let kind: ListKind
    init(data: Data, kind: ListKind) { (self.data, self.kind) = (data, kind) }
    init(configuration: ReadConfiguration) throws { (data, kind) = (configuration.file.regularFileContents ?? Data(), .json) }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper { FileWrapper(regularFileWithContents: data) }
    var name: String { "\(kind.file)-\(Date.now.formatted(.iso8601.year().month().day()))" }
}
private extension ListKind {
    var type: UTType { switch self { case .json: .json; case .mal: .xml; case .letterboxd, .imdb: .commaSeparatedText } }
}

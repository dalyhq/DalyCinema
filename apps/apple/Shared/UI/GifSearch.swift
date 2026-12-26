import SwiftUI

/// Поиск гифок. Ходит в KLIPY прямо с устройства: через свой сервер служба не разрешает.
@MainActor @Observable
final class GifSearch {
    private(set) var access: GifAccess?
    /// nil — показаны свои стикеры
    var kind: GifKind?
    var q = ""
    private(set) var found: [Sticker] = []
    private(set) var busy = false
    private(set) var trouble: String?
    struct Asked: Hashable { var kind: GifKind?; var q: String }
    var asked: Asked { Asked(kind: kind, q: q.trimmingCharacters(in: .whitespaces)) }
    @ObservationIgnored private var page = 0
    @ObservationIgnored private var last = false
    @ObservationIgnored private var run = 0

    func allow(_ api: APIClient?) async { access = try? await api?.get("/api/gifs") as GifAccess? }

    /// Новый запрос: ждём, пока перестанут печатать.
    func look() async {
        run += 1
        (page, last, busy, trouble, found) = (0, false, false, nil, [])
        guard kind != nil else { return }
        busy = !asked.q.isEmpty
        if busy, (try? await Task.sleep(for: .milliseconds(400))) == nil { return }
        busy = false
        await more()
    }
    func more() async {
        let a = asked, own = run
        guard let access, let kind = a.kind, !busy, !last, let url = KlipyPage.url(access, kind, q: a.q, page: page + 1, country: Self.country) else { return }
        busy = true
        trouble = nil
        do {
            let (data, r) = try await StickerStore.outside.data(from: url)
            guard own == run else { return }
            busy = false
            switch (r as? HTTPURLResponse)?.statusCode ?? 0 {
            case 200:
                let p = try JSONDecoder().decode(KlipyPage.self, from: data)
                page += 1
                last = p.data?.hasNext != true
                let known = Set(found.map(\.id))
                found += p.gifs(kind, q: a.q).filter { !known.contains($0.id) }
            case 429: trouble = L("Слишком часто ищем: лимит службы гифок кончился. Подождите немного")
            case 401, 403, 404: trouble = L("Служба гифок не приняла ключ. Скажите администратору")
            default: trouble = L("Гифки не загрузились")
            }
        } catch {
            guard own == run else { return }
            busy = false
            if !Task.isCancelled { trouble = L("Гифки не загрузились") }
        }
    }
    /// Служба просит отмечать, чем поделились: так она учится показывать нужное.
    static func shared(_ s: Sticker, _ api: APIClient) async {
        guard let g = s.gif, let a = try? await api.get("/api/gifs") as GifAccess?, let slug = g.slug.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(.init(charactersIn: "-_"))),
              let url = URL(string: "\(a.api)/\(g.kind.rawValue)/share/\(slug)") else { return }
        var r = URLRequest(url: url)
        r.httpMethod = "POST"
        r.setValue("application/json", forHTTPHeaderField: "Content-Type")
        r.httpBody = try? JSONEncoder().encode(["customer_id": a.who, "q": g.q])
        _ = try? await StickerStore.outside.data(for: r)
    }
    /// KLIPY ждёт страну, а не язык
    private static var country: String { (Locale.current.region?.identifier ?? "ru").lowercased() }
}

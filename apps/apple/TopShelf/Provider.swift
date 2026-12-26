@preconcurrency import TVServices

/// Верхняя полка на главном экране Apple TV: кадры во весь экран с кнопками «Воспроизвести» и «Подробнее».
/// Не вошли или сервер молчит — система показывает обычную картинку приложения.
final class TopShelfProvider: TVTopShelfContentProvider {
    override func loadTopShelfContent(completionHandler: @escaping ((any TVTopShelfContent)?) -> Void) {
        nonisolated(unsafe) let done = completionHandler
        Task { done(await Self.content()) }
    }

    private static func content() async -> sending (any TVTopShelfContent)? {
        guard let door = TopShelf.Door.kept else { return nil }
        if Lang.chosen != door.lang { Lang.chosen = door.lang }
        let api = APIClient(base: door.server, token: door.token)
        async let mine: Home? = try? api.get("/api/home", timeout: 10)
        async let wide: Explore? = try? api.get("/api/explore", ["section": Scope.all.rawValue], timeout: 10)
        let cards = await TopShelf.cards(mine, wide)
        return cards.isEmpty ? nil : TVTopShelfCarouselContent(style: .details, items: cards.map { item($0, api) })
    }

    private static func item(_ c: TopShelf.Card, _ api: APIClient) -> TVTopShelfCarouselItem {
        let i = TVTopShelfCarouselItem(identifier: c.id)
        (i.title, i.contextTitle, i.summary, i.genre) = (c.title, c.context, c.text, c.genre)
        if let ms = c.runtimeMs { i.duration = Double(ms) / 1000 }
        i.creationDate = c.year.flatMap { Calendar(identifier: .gregorian).date(from: DateComponents(year: $0, month: 7)) }
        if let h = c.height { i.mediaOptions = h >= 1600 ? .videoResolution4K : h >= 700 ? .videoResolutionHD : [] }
        i.setImageURL(c.picture(api, width: 1920), for: .screenScale1x)
        i.setImageURL(c.picture(api, width: 3840), for: .screenScale2x)
        i.playAction = c.play.map { TVTopShelfAction(url: $0.url) }
        i.displayAction = TVTopShelfAction(url: c.open.url)
        return i
    }
}

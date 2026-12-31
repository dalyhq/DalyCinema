import Foundation

/// Верхняя полка Apple TV: что видно на главном экране, пока фокус на приложении. Полку показывает расширение
/// (папка TopShelf), отдельная от приложения программа: вход оно берёт из общей связки ключей.
enum TopShelf {
    /// Куда идти за полкой. Записывает приложение, когда человек вошёл
    struct Door: Codable, Equatable, Sendable {
        var server: URL
        var token: String
        var lang: String

        private static let service = "rest.daly.cinema.shelf", account = "door"
        static var kept: Door? { Keychain.read(account, service: service).flatMap { try? JSONDecoder().decode(Door.self, from: Data($0.utf8)) } }
        static func keep(_ d: Door?) {
            guard d != kept else { return }
            Keychain.write(d.flatMap { try? JSONEncoder().encode($0) }.map { String(decoding: $0, as: UTF8.self) }, account, service: service)
        }
    }

    struct Card: Equatable, Sendable {
        var id: String
        /// Строка над названием: почему это здесь
        var context: String?
        var title: String
        var text: String?
        var genre: String?
        var runtimeMs: Int?
        var year: Int?
        var height: Int?
        var image: String
        /// Название картинкой: накладывает на кадр сервер, поэтому оба — его
        var logo: String?
        /// nil — смотреть пока нечего
        var play: AppLink?
        var open: AppLink
    }

    /// Начатое — первым, но не вместо всего: за ним кадры витрины, те же, что в приложении. Без кадра карточка не нужна.
    static func cards(_ home: Home?, _ explore: Explore?, resume: Int = 3, most: Int = 8) -> [Card] {
        let shelf = home?.shelves.first(where: \.isContinue)
        var begun: [ContinueItem] = []
        if case .resume(let items)? = shelf?.items { begun = items }
        let first = begun.prefix(resume).compactMap { i in
            Card(i.title, context: shelf?.title, text: about(i.target), play: .play(i.target.titleId, episode: i.target.episodeId), open: .title(i.title.id))
        }
        let known = Set(begun.map(\.id))
        let rest = Slide.all(explore, home).compactMap { s -> Card? in
            switch s {
            case .mine(let m):
                known.contains(m.card.id) ? nil : Card(m.card, context: m.card.reason, text: m.card.overview, play: .play(m.target.titleId, episode: m.target.episodeId), open: .title(m.card.id))
            case .wide(let d):
                if let id = d.titleId {
                    known.contains(id) ? nil : Card(TitleCard(d), context: d.why, text: d.overview, play: d.available ? .play(id, episode: nil) : nil, open: .title(id))
                } else { Card(TitleCard(d), id: d.key, context: d.why, text: d.overview, play: nil, open: .find(d.key)) }
            }
        }
        return Array((first + rest).prefix(most))
    }
    /// «2 сезон, 5 серия · осталось 18 мин»
    private static func about(_ t: PlayTarget) -> String? {
        let episode = t.season.flatMap { s in t.episode.map { L("\(s) сезон, \($0) серия") } }
        return [episode, t.positionMs > 0 ? Format.left(t.leftMs) : t.episodeTitle].compactMap(\.self).joined(separator: " · ").nonEmpty
    }
}

extension TopShelf.Card {
    fileprivate init?(_ c: TitleCard, id: String? = nil, context: String?, text: String?, play: AppLink?, open: AppLink) {
        guard let image = c.backdrop else { return nil }
        // Названия полка не пишет, его ждут на самом кадре. Наложить нечего — оно идёт первой строкой описания
        let text = Self.own(image, c.logo) == nil ? [c.title, text].compactMap(\.self).joined(separator: "\n") : text
        self.init(id: id ?? c.id, context: context, title: c.title, text: text, genre: c.genres.prefix(2).joined(separator: ", ").nonEmpty, runtimeMs: c.runtimeMs,
                  year: c.year, height: c.height, image: image, logo: Self.own(image, c.logo), play: play, open: open)
    }
    private static func own(_ image: String, _ logo: String?) -> String? {
        logo.flatMap { l in [image, l].allSatisfy { $0.hasPrefix("/api/images/") } ? l : nil }
    }
    func picture(_ api: APIClient, width: Int) -> URL? {
        guard let logo, let id = logo.split(separator: "/").last else { return api.image(image, width: width) }
        return api.image(image, width: width)?.appending(queryItems: [URLQueryItem(name: "logo", value: String(id))])
    }
}

private extension String { var nonEmpty: String? { isEmpty ? nil : self } }

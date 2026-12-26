import Foundation

// Итоги года. Слова и порядок карточек — от сервера: новая карточка появляется без обновления приложения.

/// Приглашение на главной: с середины декабря и весь январь, пока не посмотрели и не закрыли.
struct RecapInvite: Decodable, Hashable, Sendable {
    var year: Int
    var title: String
    var text: String
    var art: String?
}

struct Recap: Decodable, Hashable, Sendable {
    var year: Int
    var title: String
    var cards: [RecapCard]
    /// Идёт сезон: чем закончить — полкой `season`
    var season: String?
    /// Чем делятся
    var finale: RecapCard? { cards.last { $0.look == .finale } }
}

struct RecapCard: Hashable, Sendable {
    enum Look: String, LenientEnum { case cover, fact, list, bars, finale; static let fallback = Look.fact }
    struct Item: Decodable, Hashable, Sendable { var titleId: String; var title: String; var poster: String?; var note: String? }
    /// share — 0…1 от самой длинной
    struct Bar: Decodable, Hashable, Sendable { var name: String; var share: Double; var note: String }
    struct Fact: Decodable, Hashable, Sendable { var name: String; var value: String }
    struct Guess: Decodable, Hashable, Sendable { var question: String; var options: [String]; var answer: Int }

    var id = ""
    var look = Look.fact
    var top: String?
    var value: String?
    var text: String?
    var art: String?
    var items: [Item] = []
    var bars: [Bar] = []
    var facts: [Fact] = []
    var guess: Guess?
}

extension RecapCard: Decodable {
    private enum Key: CodingKey { case id, look, top, value, text, art, items, bars, facts, guess }
    /// Поле, которого нет или которое пусто, просто не показывается
    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        func words(_ k: Key) -> String? { (try? c.decodeIfPresent(String.self, forKey: k)).flatMap { $0.isEmpty ? nil : $0 } }
        id = words(.id) ?? ""
        look = (try? c.decode(Look.self, forKey: .look)) ?? .fallback
        (top, value, text, art) = (words(.top), words(.value), words(.text), words(.art))
        items = (try? c.decode([Item].self, forKey: .items)) ?? []
        bars = (try? c.decode([Bar].self, forKey: .bars)) ?? []
        facts = (try? c.decode([Fact].self, forKey: .facts)) ?? []
        // Вопрос без верного ответа не задать
        guess = (try? c.decodeIfPresent(Guess.self, forKey: .guess)).flatMap { $0.options.count > 1 && $0.options.indices.contains($0.answer) ? $0 : nil }
    }
}

/// Где в рассказе человек: какая карточка, угадывал ли, открыт ли ответ.
struct RecapStory: Sendable {
    let cards: [RecapCard]
    private(set) var at = 0
    private(set) var picked: [Int: Int] = [:]
    /// Карточки, где ответ уже показан
    private var open: Set<Int> = []

    init?(_ cards: [RecapCard], at: Int = 0) {
        guard !cards.isEmpty else { return nil }
        self.cards = cards
        self.at = min(max(0, at), cards.count - 1)
    }

    var card: RecapCard { cards[at] }
    var last: Bool { at == cards.count - 1 }
    /// Сначала вопрос, ответ — сама карточка
    var guess: RecapCard.Guess? { open.contains(at) ? nil : card.guess }
    var choice: Int? { picked[at] }

    mutating func pick(_ n: Int) { if guess != nil, choice == nil { picked[at] = n } }
    /// С вопроса — к ответу, с карточки — к следующей. false — дальше некуда
    @discardableResult mutating func next() -> Bool {
        if guess != nil { open.insert(at); return true }
        guard !last else { return false }
        at += 1
        return true
    }
    mutating func back() { at = max(0, at - 1) }
}

/// «214 ч» набегает от нуля. Число с единицей сервер пишет через неразрывный пробел, а «12 лет рабства» — это название, как и «1984».
enum RecapCount {
    static func counts(_ s: String, bare: Bool = false) -> Bool {
        s.count <= 14 && s.first?.isNumber == true && !s.contains(" ") && (bare || s.contains { $0.isLetter })
    }
    static func at(_ s: String, _ part: Double) -> String {
        guard part < 1 else { return s }
        return s.replacing(/\d+/) { m in Int(m.output).map { String(Int(Double($0) * max(0, part))) } ?? String(m.output) }
    }
}

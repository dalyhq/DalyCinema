import Foundation
import Synchronization

/// Язык приложения. Названия и описания приходят на языке сервера, поэтому, если человек этот язык знает, на нём говорит
/// и приложение: иначе кнопки были бы на одном языке, а фильмы — на другом. Выбор человека важнее всего.
/// Список языков в коде не записан: это папки в locales/ (locales/README.md).
struct Lang: Equatable, Sendable {
    let code: String
    static let ru = Lang(code: "ru")
    static var now: Lang { kept.withLock { $0.lang } }

    private struct Kept { var lang: Lang; var words: Bundle; var cases: [String]? }
    private static let kept = Mutex(fresh())
    private static func fresh() -> Kept {
        let l = pick()
        return Kept(lang: l, words: Bundle.main.path(forResource: l.code, ofType: "lproj").flatMap(Bundle.init(path:)) ?? .main)
    }
    /// Словарь языка приложения
    static var words: Bundle { kept.withLock { $0.words } }

    /// Языки, на которые приложение переведено
    static var all: [Lang] { Bundle.main.localizations.filter { $0 != "Base" }.sorted().map(Lang.init) }
    /// «Русский», «English», «Українська»
    var name: String {
        let n = locale.localizedString(forLanguageCode: code) ?? code
        return n.prefix(1).uppercased() + n.dropFirst()
    }

    private static let chosenKey = "language", serverKey = "serverLanguage"
    /// Выбор в настройках приложения; nil — само
    static var chosen: String? {
        get { UserDefaults.standard.string(forKey: chosenKey) }
        set { UserDefaults.standard.set(newValue, forKey: chosenKey); kept.withLock { $0 = fresh() } }
    }
    /// Язык сервера стал известен
    static func server(_ code: String?) {
        guard let code, code != UserDefaults.standard.string(forKey: serverKey) else { return }
        UserDefaults.standard.set(code, forKey: serverKey)
        kept.withLock { $0 = fresh() }
    }
    private static func pick() -> Lang {
        // Без словаря рядом (проверки без приложения) остаются сами фразы, а они русские
        guard Bundle.main.path(forResource: "Localizable", ofType: "strings", inDirectory: nil, forLocalization: "en") != nil else { return .ru }
        let d = UserDefaults.standard, key = "AppleLanguages"
        // Язык приложения бывает выбран и в настройках системы
        let own = d.persistentDomain(forName: Bundle.main.bundleIdentifier ?? "")?[key] ?? d.volatileDomain(forName: UserDefaults.argumentDomain)[key]
        return Lang(code: pick(all.map(\.code), chosen: chosen, own: own != nil, server: d.string(forKey: serverKey), knows: Locale.preferredLanguages,
                               system: Bundle.main.preferredLocalizations.first ?? "en"))
    }
    /// `own` — язык приложения выбран в системе, `knows` — языки устройства
    static func pick(_ all: [String], chosen: String?, own: Bool, server: String?, knows: [String], system: String) -> String {
        if let chosen, all.contains(chosen) { return chosen }
        let base = { (s: String) in String(s.prefix { $0 != "-" && $0 != "_" }) }
        guard !own, let s = server.map(base), all.contains(s), knows.contains(where: { base($0) == s }) else { return system }
        return s
    }
    var locale: Locale { Locale(identifier: code) }

    /// Какая из форм слова нужна числу: 0 — первая. Правила знает система, формы стоят в порядке one, two, few, many, other.
    func form(_ n: Int) -> Int {
        guard self != .ru else {
            let a = abs(n) % 100, b = a % 10
            return (11...19).contains(a) ? 2 : b == 1 ? 0 : (2...4).contains(b) ? 1 : 2
        }
        let cases = Self.cases
        return cases.firstIndex(of: name(abs(n))) ?? cases.count - 1
    }
    private func name(_ n: Int) -> String { String(format: Self.words.localizedString(forKey: "n", value: nil, table: "Plurals"), locale: locale, n) }
    /// Случаи, которые у языка бывают с целыми числами
    private static var cases: [String] {
        if let c = kept.withLock({ $0.cases }) { return c }
        let met = Set((0...200).map(now.name))
        let c = ["zero", "one", "two", "few", "many", "other"].filter(met.contains)
        kept.withLock { $0.cases = c }
        return c
    }
}

/// Фраза из кода: ключ с `%@` на месте подстановок и сами подстановки. Неразрывный пробел в ключе — обычный.
struct Phrase: ExpressibleByStringInterpolation {
    let source: String
    let key: String
    let args: [String]

    init(stringLiteral value: String) { (source, key, args) = (value, Self.plain(Parts.escaped(value)), []) }
    init(stringInterpolation i: Parts) { (source, key, args) = (i.source, Self.plain(i.key), i.args) }
    private static func plain(_ s: String) -> String { s.contains("\u{00A0}") ? s.replacing("\u{00A0}", with: " ") : s }

    struct Parts: StringInterpolationProtocol {
        var source = "", key = "", args: [String] = []
        init(literalCapacity: Int, interpolationCount: Int) {}
        mutating func appendLiteral(_ s: String) {
            source += s
            key += Self.escaped(s)
        }
        static func escaped(_ s: String) -> String { s.contains("%") ? s.replacing("%", with: "%%") : s }
        mutating func appendInterpolation(_ v: some CustomStringConvertible) {
            source += v.description
            key += "%@"
            args.append(v.description)
        }
    }

    func text(_ lang: Lang) -> String {
        guard lang != .ru else { return source }
        return Self.fill(Lang.words.localizedString(forKey: key, value: nil, table: nil), args)
    }
    /// `%@` по порядку, `%2$@` по номеру, `%%` — процент. Свой разбор: `String(format:)` с чужим числом подстановок роняет приложение.
    static func fill(_ s: String, _ args: [String]) -> String {
        guard s.contains("%") else { return s }
        var out = "", next = 0, rest = s[...]
        while let at = rest.firstIndex(of: "%") {
            out += rest[..<at]
            rest = rest[rest.index(after: at)...]
            if rest.first == "%" { out += "%"; rest = rest.dropFirst(); continue }
            var n = next
            if let d = rest.first?.wholeNumberValue, rest.dropFirst().first == "$" { n = d - 1; rest = rest.dropFirst(2) } else { next += 1 }
            if rest.first == "@" { rest = rest.dropFirst() }
            if args.indices.contains(n) { out += args[n] }
        }
        return out + rest
    }
}

/// Русская фраза на языке приложения. Переводы — `locales/<язык>/apps.json`, проверяет их `scripts/words.py`.
func L(_ p: Phrase) -> String { p.text(.now) }
extension String {
    /// Для имён разделов, записанных в самом перечислении
    var local: String { Phrase(stringLiteral: self).text(.now) }
}

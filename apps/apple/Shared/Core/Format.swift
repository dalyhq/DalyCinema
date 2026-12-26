import Foundation

/// Подписи интерфейса: длительности, склонения, дорожки.
enum Format {
    /// Во сколько раз мельче становится крупное название. Пороги — как на сайте (`utils/heading.ts`).
    static func headingScale(_ title: String) -> Double { title.count > 60 ? 0.58 : title.count > 28 ? 0.78 : 1 }

    static let nb = "\u{00A0}"
    /// Дробная часть: 7,8 по-русски и 7.8 по-английски
    static var comma: String { Lang.now.locale.decimalSeparator ?? "." }

    /// Формы русские; переводят их вместе, ключом «серия|серии|серий»
    static func plural(_ n: Int, _ one: String, _ few: String, _ many: String) -> String {
        let forms = Phrase(stringLiteral: "\(one)|\(few)|\(many)").text(.now).split(separator: "|")
        return String(forms[min(Lang.now.form(n), forms.count - 1)])
    }
    static func count(_ n: Int, _ one: String, _ few: String, _ many: String) -> String {
        "\(n)\(nb)\(plural(n, one, few, many))"
    }

    /// 1:34, 1:02:03
    static func clock(_ ms: Int) -> String {
        let s = max(0, ms) / 1000
        let h = s / 3600, m = s / 60 % 60, r = s % 60
        let two = { (n: Int) in n < 10 ? "0\(n)" : "\(n)" }
        return h > 0 ? "\(h):\(two(m)):\(two(r))" : "\(m):\(two(r))"
    }
    /// «1 ч 58 мин», «24 мин»
    static func runtime(_ ms: Int) -> String {
        let total = max(1, Int((Double(ms) / 60_000).rounded()))
        let h = total / 60, m = total % 60
        if h == 0 { return L("\(m)\u{00A0}мин") }
        return m == 0 ? L("\(h)\u{00A0}ч") : L("\(h)\u{00A0}ч \(m)\u{00A0}мин")
    }
    static func left(_ ms: Int) -> String { L("осталось \(runtime(ms))") }

    /// «только что», «5 минут назад», «вчера»; старше месяца — дата
    static func ago(_ d: Date, now: Date = .now) -> String {
        let min = Int((now.timeIntervalSince(d) / 60).rounded())
        if min < 1 { return L("только что") }
        let f = RelativeDateTimeFormatter()
        f.locale = Lang.now.locale
        f.dateTimeStyle = .named
        if min < 60 { return f.localizedString(from: DateComponents(minute: -min)) }
        if min < 1440 { return f.localizedString(from: DateComponents(hour: -Int((Double(min) / 60).rounded()))) }
        if min < 43_200 { return f.localizedString(from: DateComponents(day: -Int((Double(min) / 1440).rounded()))) }
        return d.formatted(.dateTime.day().month(.wide).year().locale(Lang.now.locale))
    }

    static func people(_ n: Int) -> String { count(n, "человек", "человека", "человек") }
    static func titles(_ n: Int) -> String { count(n, "тайтл", "тайтла", "тайтлов") }

    /// 1, 2, 3, 5 → «1–3, 5»
    static func ranges(_ numbers: [Int]) -> String {
        var out: [(Int, Int)] = []
        for n in Set(numbers).sorted() { if let l = out.last, l.1 == n - 1 { out[out.count - 1].1 = n } else { out.append((n, n)) } }
        return out.map { $0 == $1 ? "\($0)" : "\($0)–\($1)" }.joined(separator: ", ")
    }

    /// «+150 мс», «−1,2 с», «0»
    static func offset(_ ms: Int) -> String {
        guard ms != 0 else { return "0" }
        let a = abs(ms), sign = ms > 0 ? "+" : "−"
        if a < 1000 { return L("\(sign)\(a)\u{00A0}мс") }
        return L("\(sign)\(String(format: "%g", Double(a) / 1000).replacing(".", with: Format.comma))\u{00A0}с")
    }

    // MARK: Заявки и слежение

    static func seasons(_ list: [Int]) -> String? { list.isEmpty ? nil : L("Сезоны: \(ranges(list))") }
    /// «Не хватает 3 серий · искали час назад»
    static func follow(_ f: Follow, _ kind: Kind, now: Date = .now) -> String {
        let lacks = kind == .movie ? (f.missing > 0 ? L("Фильма ещё нет") : L("Фильм на\u{00A0}месте"))
            : f.missing > 0 ? L("Не\u{00A0}хватает \(count(f.missing, "серии", "серий", "серий"))") : L("Всё на\u{00A0}месте")
        let looked = f.missing == 0 && kind == .movie ? nil : f.checkedAt.map { L("искали \(ago($0, now: now))") } ?? L("скоро поищем")
        return [f.mode == .season ? seasons(f.seasons) : nil, lacks, looked].compactMap(\.self).joined(separator: " · ")
    }

    static func rating(_ r: Double) -> String { String(format: "%.1f", r).replacing(".", with: Format.comma) }

    static func size(_ bytes: Int) -> String {
        let gb = Double(bytes) / 1_000_000_000
        let v = gb >= 1 ? gb : Double(bytes) / 1_000_000
        let n = String(format: gb >= 1 ? "%.1f" : "%.0f", v).replacing(".", with: Format.comma)
        return "\(n)\(nb)\(gb >= 1 ? L("ГБ") : L("МБ"))"
    }

    static func speed(_ r: Float) -> String {
        String(format: "%g", r).replacing(".", with: Format.comma) + "×"
    }

    // MARK: Дорожки

    static func dub(_ t: DubType) -> String? {
        switch t {
        case .original: L("Оригинал")
        case .dub: L("Дубляж")
        case .multi: L("Многоголосая")
        case .two: L("Двухголосая")
        case .single: L("Одноголосая")
        case .author: L("Авторская")
        case .unknown: nil
        }
    }
    static func codec(_ c: String) -> String {
        switch c.lowercased() {
        case "eac3": "E-AC-3"
        case "ac3": "AC-3"
        case "aac": "AAC"
        case "truehd": "TrueHD"
        case "dts": "DTS"
        case "opus": "Opus"
        case "vorbis": "Vorbis"
        case "hevc": "HEVC"
        case "h264": "H.264"
        case let s where s.hasPrefix("pcm"): "PCM"
        case let s: s.uppercased()
        }
    }
    static func channels(_ n: Int) -> String {
        switch n { case 1: L("моно"); case 2: "2.0"; case 3: "2.1"; case 6: "5.1"; case 8: "7.1"; default: "\(n).0" }
    }
    /// Язык дорожки словами человека: сервер называет его по-русски
    static func tongue(_ code: String?, _ name: String) -> String { code.map { $0 == "und" ? name : language($0) } ?? name }
    /// «Jaskier», «Оригинал», «Комментарии режиссёра»
    static func audioName(_ a: AudioTrack) -> String {
        if let s = a.studio, !s.isEmpty { return s }
        if a.dubType == .original { return L("Оригинал") }
        if let t = a.title, !t.isEmpty { return t }
        return dub(a.dubType) ?? tongue(a.lang, a.langName)
    }
    /// «Русский · Многоголосая · E-AC-3 5.1»
    static func audioMeta(_ a: AudioTrack) -> String {
        let name = audioName(a), lang = tongue(a.lang, a.langName)
        var p = name == lang ? [] : [lang]
        if let d = dub(a.dubType), d != name { p.append(d) }
        p.append("\(codec(a.codec)) \(channels(a.channels))")
        if let o = a.offsetMs, o != 0 { p.append(L("сдвиг \(o > 0 ? "+" : "−")\(abs(o))\u{00A0}мс")) }
        return p.joined(separator: " · ")
    }
    static func subtitleName(_ s: SubtitleTrack) -> String {
        let lang = tongue(s.lang, s.langName)
        if s.forced { return L("\(lang) · надписи") }
        return s.sdh ? L("\(lang) · для слабослышащих") : lang
    }
    static func subtitleMeta(_ s: SubtitleTrack) -> String {
        [s.title, s.format == .bitmap ? L("графические, впечатываются в кадр") : s.format.rawValue.uppercased()]
            .compactMap(\.self).filter { !$0.isEmpty }.joined(separator: " · ")
    }
    static func versionMeta(_ v: Version) -> String {
        var p = [codec(v.codec)]
        if let h = v.hdr { p.append(h == .dv ? "Dolby Vision" : h == .hlg ? "HLG" : "HDR") }
        p.append(size(v.sizeBytes))
        return p.joined(separator: " · ")
    }
    static func quality(_ q: Quality) -> String { q == .original ? L("Исходное") : "\(q.rawValue)p" }

    static func marker(_ t: MarkerType) -> String {
        switch t {
        case .recap: L("Пересказ")
        case .opening: L("Опенинг")
        case .ending: L("Эндинг")
        case .preview: L("Анонс")
        case .credits: L("Титры")
        case .unknown: L("Отметка")
        }
    }
    static func skip(_ t: MarkerType) -> String {
        switch t {
        case .recap: L("Пропустить пересказ")
        case .opening: L("Пропустить опенинг")
        case .ending: L("Пропустить эндинг")
        case .preview: L("Пропустить анонс")
        case .credits: L("Пропустить титры")
        case .unknown: L("Пропустить")
        }
    }

    // MARK: Раздачи

    /// «4K · HDR · WEB-DL», «SD · DVDRip»
    static func releaseQuality(_ r: TitleRelease) -> String {
        let size = r.height.map { $0 >= 2000 ? "4K" : "\($0)p" } ?? (r.sd == true ? "SD" : nil)
        let hdr: String? = switch r.hdr {
        case nil: nil
        case "dv": "Dolby Vision"
        case "hdr10+": "HDR10+"
        case "hlg": "HLG"
        default: "HDR"
        }
        return [size, hdr, r.rip].compactMap(\.self).joined(separator: " · ")
    }
    /// «2 сезон, серии 1–12», «сезоны 1–3»; у фильма — ничего
    static func releaseScope(_ r: TitleRelease) -> String? {
        let s = r.seasons.sorted()
        let seasons: String? = switch s.count {
        case 0: nil
        case 1: L("\(s[0]) сезон")
        default: s.last! - s[0] == s.count - 1 ? L("сезоны \(s[0])–\(s.last!)") : L("сезоны ") + s.map(String.init).joined(separator: ", ")
        }
        let episodes = r.episodes.map {
            s.count > 1 && $0.from == 1 ? count($0.to - $0.from + 1, "серия", "серии", "серий") : $0.from == $0.to ? L("\($0.from) серия") : L("серии \($0.from)–\($0.to)")
        }
        let parts = [seasons, episodes].compactMap(\.self)
        return parts.isEmpty ? nil : parts.joined(separator: ", ")
    }
    static func dubKind(_ voice: String?) -> String? {
        switch voice {
        case "dub": L("Дубляж")
        case "multi": L("Многоголосая")
        case "two": L("Двухголосая")
        case "single": L("Одноголосая")
        case "author": L("Авторская")
        default: nil
        }
    }
    /// «Дубляж, LostFilm · оригинал · субтитры: русский»; перевод не назван — языки
    static func releaseVoices(_ r: TitleRelease) -> String? {
        let name = { (code: String) in Lang.now.locale.localizedString(forLanguageCode: code) ?? code }
        let voice = ([dubKind(r.voice)].compactMap(\.self) + r.studios).joined(separator: ", ")
        let langs = r.langs.map(name).joined(separator: ", ")
        let subs = (r.subs ?? []).map(name).joined(separator: ", ")
        let parts = [voice.isEmpty ? langs : voice, r.original == true ? L("оригинал") : "", subs.isEmpty ? "" : L("субтитры: \(subs)")].filter { !$0.isEmpty }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
    /// «12,4 ГБ · 84 раздающих · Источник»
    static func releaseMeta(_ r: TitleRelease) -> String {
        [r.sizeBytes > 0 ? size(r.sizeBytes) : nil, r.seeders.map { count($0, "раздающий", "раздающих", "раздающих") }, r.indexer]
            .compactMap(\.self).joined(separator: " · ")
    }

    /// «MKV · HEVC · 5,4 Мбит/с · 12 видео»
    static func insideFile(_ i: Inside) -> String {
        let rate = i.bitrate.map { L("\((Double($0) / 1e6).formatted(.number.precision(.fractionLength(0...1)).locale(Lang.now.locale)))\u{00A0}Мбит/с") }
        return [i.container, i.codec?.uppercased(), rate, i.files.flatMap { $0 > 1 ? L("\($0)\u{00A0}видео") : nil }].compactMap(\.self).joined(separator: " · ")
    }
    /// «Русский: Дубляж, Северные голоса · 5.1 · отдельный файл»
    static func insideSound(_ a: Inside.Sound) -> String {
        let kind = a.voice == "original" ? L("Оригинал") : dubKind(a.voice)
        let who = [kind, a.studio ?? a.name].compactMap(\.self).joined(separator: ", ")
        let wide = switch a.channels ?? 0 { case 6: "5.1"; case 8: "7.1"; case 2: "2.0"; case 1: "1.0"; default: String?.none }
        let rest = [who.isEmpty ? nil : who, wide, a.outer == true ? L("отдельный файл") : nil].compactMap(\.self).joined(separator: " · ")
        let lang = a.lang.map(language) ?? L("Язык не указан")
        return rest.isEmpty ? lang : "\(lang): \(rest)"
    }
    static func insideSubs(_ i: Inside) -> String? {
        var seen: [String] = []
        for s in i.subs { let l = s.lang.map(language) ?? L("язык не указан"); if !seen.contains(l) { seen.append(l) } }
        return seen.isEmpty ? nil : L("Субтитры: ") + seen.joined(separator: ", ").lowercased()
    }
    private static func language(_ code: String) -> String {
        let name = Lang.now.locale.localizedString(forLanguageCode: code) ?? code
        return name.prefix(1).uppercased() + name.dropFirst()
    }

    // MARK: Тайтлы

    static func kind(_ k: Kind, anime: Bool) -> String {
        k == .movie ? (anime ? L("Аниме-фильм") : L("Фильм")) : (anime ? L("Аниме") : L("Сериал"))
    }
    static func seasons(_ n: Int) -> String { count(n, "сезон", "сезона", "сезонов") }
    static func episodes(_ n: Int) -> String { count(n, "серия", "серии", "серий") }
    static func season(_ s: Season) -> String { s.number == 0 ? (s.name ?? L("Спецвыпуски")) : L("\(s.number) сезон") }

    /// Под узким постером: год и длина
    static func short(_ t: TitleCard) -> String {
        var t = t
        t.ageRating = nil
        return meta(t, genres: 0)
    }
    static func meta(_ t: TitleCard, genres: Int = 2) -> String {
        var p: [String] = []
        if let y = t.year { p.append(String(y)) }
        if t.kind == .series {
            if let s = t.seasonCount, s > 1 { p.append(seasons(s)) } else if let e = t.episodeCount, e > 0 { p.append(episodes(e)) }
        } else if let r = t.runtimeMs, r > 0 { p.append(runtime(r)) }
        if genres > 0, !t.genres.isEmpty { p.append(t.genres.prefix(genres).joined(separator: ", ")) }
        if let a = t.ageRating { p.append(a) }
        return p.joined(separator: " · ")
    }
    /// «Продолжить 2×07», «Смотреть», «Смотреть снова»
    static func play(_ t: PlayTarget) -> String {
        let ep = t.season.flatMap { s in t.episode.map { "\(s)×\($0 < 10 ? "0" : "")\($0)" } }
        let verb = switch t.state { case .resume: L("Продолжить"); case .rewatch: L("Смотреть снова"); case .start, .next: L("Смотреть") }
        return [verb, ep].compactMap(\.self).joined(separator: " ")
    }
    static func place(_ t: PlayTarget) -> String? {
        guard let s = t.season, let e = t.episode else { return nil }
        return L("\(s) сезон · \(e) серия")
    }
    /// «7. Поезд без окон»; без названия — «Серия 7»
    static func heading(_ e: Episode) -> String { e.title.map { "\(e.number). \($0)" } ?? L("Серия \(e.number)") }
    static func episode(_ e: Episode) -> String {
        L("\(e.season) сезон, \(e.number) серия") + (e.title.map { " · \($0)" } ?? "")
    }
}

extension String {
    /// Причина с сервера, стоящая отдельной строкой: с большой буквы
    var sentence: String { prefix(1).uppercased() + dropFirst() }
}

//! Языки: из названий и кодов ISO 639-1/2 в двухбуквенный код.

const LANGS: &[(&str, &[&str])] = &[
    ("ru", &["ru", "rus", "russian", "рус", "русский", "русская", "русские", "russkij"]),
    ("en", &["en", "eng", "english", "англ", "английский", "английская", "английские"]),
    ("ja", &["ja", "jpn", "jap", "jp", "japanese", "яп", "японский", "японская"]),
    ("uk", &["uk", "ukr", "ua", "ukrainian", "укр", "украинский", "украинская", "українська", "український"]),
    ("de", &["de", "ger", "deu", "german", "deutsch", "нем", "немецкий"]),
    ("fr", &["fr", "fre", "fra", "french", "français", "франц", "французский"]),
    ("es", &["es", "spa", "spanish", "español", "castellano", "испанский"]),
    ("it", &["it", "ita", "italian", "italiano", "итальянский"]),
    ("pt", &["pt", "por", "portuguese", "português", "португальский"]),
    ("pl", &["pl", "pol", "polish", "polski", "польский"]),
    ("cs", &["cs", "cze", "ces", "czech", "чешский"]),
    ("tr", &["tr", "tur", "turkish", "турецкий"]),
    ("ko", &["ko", "kor", "korean", "корейский"]),
    ("zh", &["zh", "chi", "zho", "chinese", "китайский", "chs", "cht"]),
    ("kk", &["kk", "kaz", "kazakh", "казахский"]),
    ("be", &["be", "bel", "belarusian", "белорусский"]),
    ("sv", &["sv", "swe", "swedish", "шведский"]),
    ("no", &["no", "nor", "nob", "norwegian", "норвежский"]),
    ("da", &["da", "dan", "danish", "датский"]),
    ("fi", &["fi", "fin", "finnish", "финский"]),
    ("nl", &["nl", "dut", "nld", "dutch", "нидерландский", "голландский"]),
    ("he", &["he", "heb", "hebrew", "иврит"]),
    ("ar", &["ar", "ara", "arabic", "арабский"]),
    ("hi", &["hi", "hin", "hindi", "хинди"]),
    ("hu", &["hu", "hun", "hungarian", "венгерский"]),
    ("ro", &["ro", "rum", "ron", "romanian", "румынский"]),
    ("el", &["el", "gre", "ell", "greek", "греческий"]),
    ("th", &["th", "tha", "thai", "тайский"]),
    ("vi", &["vi", "vie", "vietnamese", "вьетнамский"]),
    ("id", &["id", "ind", "indonesian", "индонезийский"]),
    ("lv", &["lv", "lav", "latvian", "латышский"]),
    ("lt", &["lt", "lit", "lithuanian", "литовский"]),
    ("et", &["et", "est", "estonian", "эстонский"]),
    ("ka", &["ka", "geo", "kat", "georgian", "грузинский"]),
    ("hy", &["hy", "arm", "hye", "armenian", "армянский"]),
];

/// Двухбуквенный код по названию языка или коду; регион (`pt-BR`) отбрасывается.
///
/// Неизвестное слово — `None`; `und` и `mul` — тоже.
pub fn lang_code(word: &str) -> Option<&'static str> {
    let w = word.trim().to_lowercase();
    if let Some(code) = exact(&w) {
        return Some(code);
    }
    let (base, region) = w.split_once(['-', '_'])?;
    // «pt-BR» — язык с регионом, а «no-name» — нет
    (base.len() <= 3 && (2..=4).contains(&region.len())).then(|| exact(base)).flatten()
}

fn exact(w: &str) -> Option<&'static str> {
    LANGS.iter().find(|(_, names)| names.contains(&w)).map(|(code, _)| *code)
}

/// Слово-язык в имени файла. Двухбуквенные коды слишком похожи на обычные слова («no», «it», «he»),
/// поэтому их берём только там, где язык ожидаем: в хвосте имени озвучки или субтитров.
pub(crate) fn lang_word(word: &str, short: bool) -> Option<&'static str> {
    let n = word.chars().count();
    if n < 2 || (n == 2 && !short) {
        return None;
    }
    // «est», «ind», «fin», «dan» и подобные — тоже слова; в именах релизов они языком не бывают
    const AMBIGUOUS: &[&str] = &[
        "est", "ind", "fin", "dan", "arm", "por", "bel", "nor", "lit", "hun", "geo", "tha", "vie", "pol", "tur", "spa", "ara", "chi",
        "ces", "ron", "dut", "rum", "swe", "kat",
    ];
    let w = word.to_lowercase();
    if !short && AMBIGUOUS.contains(&w.as_str()) {
        return None;
    }
    lang_code(&w)
}

//! Студии и телесети, которые можно выбрать на витрине. Номера TMDB и AniList проверены поиском 22 декабря 2026 года.

pub struct Brand {
    pub id: &'static str,
    pub name: &'static str,
    /// Чьи фильмы: номера компаний TMDB через «|». Пусто — фильмов нет
    pub companies: &'static str,
    /// Чьи сериалы: номера компаний
    pub series: &'static str,
    /// …или телесетей
    pub networks: &'static str,
    /// Откуда взять логотип
    pub logo: &'static str,
    /// Номер студии AniList: у него есть смысл только для аниме
    pub anilist: Option<i64>,
    /// Делает только аниме: показывается в его разделе
    pub studio: bool,
}

const fn film(id: &'static str, name: &'static str, companies: &'static str, series: &'static str, logo: &'static str) -> Brand {
    Brand { id, name, companies, series, networks: "", logo, anilist: None, studio: false }
}
const fn tv(id: &'static str, name: &'static str, companies: &'static str, networks: &'static str, logo: &'static str) -> Brand {
    Brand { id, name, companies, series: "", networks, logo, anilist: None, studio: false }
}
const fn anime(id: &'static str, name: &'static str, company: &'static str, logo: &'static str, anilist: i64) -> Brand {
    Brand { id, name, companies: company, series: company, networks: "", logo, anilist: Some(anilist), studio: true }
}

pub const BRANDS: &[Brand] = &[
    // Marvel Studios, Marvel Entertainment (Люди Икс, Человек-паук у Sony), Marvel Television
    film("marvel", "Marvel", "420|7505", "420|7505|38679", "/company/420"),
    // Walt Disney Pictures и Walt Disney Animation Studios; сериалы — Disney+
    tv("disney", "Disney", "2|6125", "2739", "/company/2"),
    film("pixar", "Pixar", "3", "3", "/company/3"),
    film("lucasfilm", "Star Wars / Lucasfilm", "1", "1|108270", "/company/1"),
    film("dc", "DC", "429|9993|184898", "429|9993|184898", "/company/429"),
    tv("netflix", "Netflix", "178464|185004|198834|145174|171251", "213", "/network/213"),
    tv("hbo", "HBO", "3268|7429", "49|3186", "/network/49"),
    tv("apple", "Apple TV", "194232", "2552", "/network/2552"),
    // Amazon MGM Studios и прежняя Amazon Studios
    tv("amazon", "Prime Video", "210099|20580", "1024", "/network/1024"),
    film("warner", "Warner Bros.", "174", "", "/company/174"),
    film("universal", "Universal", "33", "", "/company/33"),
    tv("paramount", "Paramount", "4", "4330", "/company/4"),
    film("sony", "Sony / Columbia", "5|34", "", "/company/5"),
    film("dreamworks", "DreamWorks", "521", "521|42141", "/company/521"),
    film("illumination", "Illumination", "6704", "", "/company/6704"),
    film("a24", "A24", "41077", "41077", "/company/41077"),
    Brand { studio: false, ..anime("ghibli", "Studio Ghibli", "10342", "/company/10342", 21) },
    tv("hulu", "Hulu", "", "453", "/network/453"),
    tv("fx", "FX", "", "88", "/network/88"),
    tv("amc", "AMC", "", "174", "/network/174"),
    anime("mappa", "MAPPA", "21444", "/company/21444", 569),
    anime("ufotable", "ufotable", "5887", "/company/5887", 43),
    anime("kyoto", "Kyoto Animation", "5438", "/company/5438", 2),
    anime("madhouse", "Madhouse", "3464", "/company/3464", 11),
    anime("bones", "Bones", "2849", "/company/2849", 4),
    anime("wit", "Wit Studio", "31058", "/company/31058", 858),
    anime("toei", "Toei Animation", "5542", "/company/5542", 18),
    anime("cloverworks", "CloverWorks", "121589", "/company/121589", 6222),
    anime("a1", "A-1 Pictures", "13113", "/company/13113", 561),
    anime("ig", "Production I.G", "529", "/company/529", 10),
    anime("pierrot", "Pierrot", "3234", "/company/3234", 1),
    anime("trigger", "Trigger", "50908", "/company/50908", 803),
    anime("saru", "Science SARU", "99494", "/company/99494", 6145),
    anime("sunrise", "Sunrise", "3153", "/company/3153", 14),
    anime("david", "David Production", "45188", "/company/45188", 287),
];

pub fn find(id: &str) -> Option<&'static Brand> {
    BRANDS.iter().find(|b| b.id == id)
}

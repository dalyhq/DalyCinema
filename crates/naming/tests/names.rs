//! Имена той же формы, что встречаются в настоящих медиатеках.

use dalycinema_naming::{Extra, FileKind, Hint, Parsed, Special, parse};

/// Ожидание одной строкой: «название|год|сезон|серии», пустое поле — «нет».
fn short(p: &Parsed) -> String {
    let n = |v: Option<i32>| v.map(|v| v.to_string()).unwrap_or_default();
    let e: Vec<String> = p.episodes.iter().map(i32::to_string).collect();
    format!("{}|{}|{}|{}", p.title, n(p.year), n(p.season), e.join(","))
}

fn check(hint: Hint, rows: &[(&str, &str)]) {
    let bad: Vec<String> = rows
        .iter()
        .filter_map(|(path, want)| {
            let got = short(&parse(path, hint));
            (got != *want).then(|| format!("{path}\n   ждали {want}\n   вышло {got}"))
        })
        .collect();
    assert!(bad.is_empty(), "{} из {}:\n{}", bad.len(), rows.len(), bad.join("\n"));
}

#[test]
fn movies() {
    check(
        Hint::Movies,
        &[
            ("Интерстеллар (2014)/Интерстеллар (2014) 1080p BluRay.mkv", "Интерстеллар|2014||"),
            ("Interstellar.2014.2160p.UHD.BluRay.x265.10bit.HDR-GROUP.mkv", "Interstellar|2014||"),
            ("1917.2019.1080p.BluRay.x264.mkv", "1917|2019||"),
            ("1917 (2019).mkv", "1917|2019||"),
            ("1917.mkv", "1917|||"),
            ("2012.2009.BDRip.1080p.mkv", "2012|2009||"),
            ("2012 (2009)/2012.mkv", "2012|2009||"),
            ("2012.1080p.mkv", "2012|||"),
            ("Blade Runner 2049 (2017) 2160p.mkv", "Blade Runner 2049|2017||"),
            ("Blade.Runner.2049.1080p.WEB-DL.mkv", "Blade Runner 2049|||"),
            ("Blade.Runner.2049.2017.1080p.mkv", "Blade Runner 2049|2017||"),
            ("2001.A.Space.Odyssey.1968.mkv", "2001 A Space Odyssey|1968||"),
            ("Матрица.The.Matrix.1999.BDRip.1080p.mkv", "Матрица|1999||"),
            ("Ёлки 2 (2011).avi", "Ёлки 2|2011||"),
            ("Mr. Robot Movie (2015).mkv", "Mr. Robot Movie|2015||"),
            ("Ocean's.Eleven.2001.mkv", "Ocean's Eleven|2001||"),
            ("Трилогия Матрица (1999-2003)/Матрица (1999).mkv", "Матрица|1999||"),
            ("Marvel/Iron Man (2008).mkv", "Iron Man|2008||"),
            ("Дюна (2021) {tmdb-438631}/movie.mkv", "Дюна|2021||"),
            ("Дюна (2021)/1.mkv", "Дюна|2021||"),
            ("Дюна_(2021)_[2160p].mkv", "Дюна|2021||"),
            ("Бегущий по лезвию (1982) Final Cut 1080p.mkv", "Бегущий по лезвию|1982||"),
            ("Alien.Directors.Cut.1979.mkv", "Alien|1979||"),
            ("Se7en 1995 REMUX.mkv", "Se7en|1995||"),
            ("Movie 43 (2013).mkv", "Movie 43|2013||"),
            ("Брат.2.2000.DVDRip.avi", "Брат 2|2000||"),
            ("Mr. Holland's Opus (1995).mkv", "Mr. Holland's Opus|1995||"),
            ("Амели (Le Fabuleux Destin) (2001).mkv", "Амели|2001||"),
            ("Аватар 3D (2009) 1920x1080.mkv", "Аватар 3D|2009||"),
            ("Тихое место.mkv", "Тихое место|||"),
            ("Дюна (2021).ru.forced.srt", "Дюна|2021||"),
            ("Дюна (2021).rus.[Red Head Sound].mka", "Дюна|2021||"),
            ("It (2017).mkv", "It|2017||"),
            ("It.srt", "It|||"),
            ("No.ru.srt", "No|||"),
            ("Дюна (2021)/BDMV/STREAM/00001.m2ts", "Дюна|2021||"),
            ("Wonder.Woman.1984.2020.WEB-DL.mkv", "Wonder Woman 1984|2020||"),
            ("Крёстный отец II (1974) [1080p]/Крёстный отец II.mkv", "Крёстный отец II|1974||"),
            ("Достучаться до небес / Knockin (1997).mkv", "Knockin|1997||"),
            ("Avengers Endgame 2019 IMAX 2160p WEBRip.mkv", "Avengers Endgame|2019||"),
            ("Джентльмены.2019.UHD.BDRemux.2160p.HDR.DV.mkv", "Джентльмены|2019||"),
            ("10.Cloverfield.Lane.2016.1080p.mkv", "10 Cloverfield Lane|2016||"),
            ("Сталкер (1979) [imdbid-tt0079944].mkv", "Сталкер|1979||"),
        ],
    );
}

#[test]
fn series() {
    check(
        Hint::Series,
        &[
            ("Breaking Bad/Season 01/Breaking.Bad.S01E02.1080p.BluRay.mkv", "Breaking Bad||1|2"),
            ("Breaking.Bad.S05E14.Ozymandias.1080p.WEB-DL.mkv", "Breaking Bad||5|14"),
            ("Во все тяжкие (2008)/Сезон 5/S05E14.mkv", "Во все тяжкие|2008|5|14"),
            ("Во все тяжкие/Сезон 1/02. Кот в мешке.mkv", "Во все тяжкие||1|2"),
            ("Во все тяжкие/1 сезон/Во все тяжкие 1x03.avi", "Во все тяжкие||1|3"),
            ("Friends.S01E01E02.mkv", "Friends||1|1,2"),
            ("Friends.S01E01-E03.1080p.mkv", "Friends||1|1,2,3"),
            ("Friends.S01E05-1080p.mkv", "Friends||1|5"),
            ("Friends - 10x17-18 - The Last One.mkv", "Friends||10|17,18"),
            ("Шерлок 2 сезон 7 серия.mkv", "Шерлок||2|7"),
            ("Шерлок. Сезон 2 Серия 3 (1080p).mkv", "Шерлок||2|3"),
            ("Шерлок/2-й сезон/03 серия.mkv", "Шерлок||2|3"),
            ("24/Season 1/24.S01E05.mkv", "24||1|5"),
            ("Extras/Season 1/Extras.S01E01.mkv", "Extras||1|1"),
            ("Sherlock (2010)/Specials/S00E01 - Pilot.mkv", "Sherlock|2010|0|1"),
            ("Mr.Robot.S02E01.720p.HDTV.x264.mkv", "Mr Robot||2|1"),
            ("The Office (US) (2005)/Season 3/The Office (US) - S03E01 - Gay Witch Hunt.mkv", "The Office (US)|2005|3|1"),
            ("Чернобыль/01.mkv", "Чернобыль|||1"),
            ("Чернобыль/Чернобыль - 01 - 1.23.45.mkv", "Чернобыль|||1"),
            ("Чернобыль.S01.2019.WEB-DL/Chernobyl.S01E03.mkv", "Чернобыль|2019|1|3"),
            ("Кухня/Сезон 2/Серия 21.avi", "Кухня||2|21"),
            ("Кухня.s02.e21.avi", "Кухня||2|21"),
            ("12 Monkeys S01E01.mkv", "12 Monkeys||1|1"),
            ("Доктор Кто/Season 05/Rus Sound/[LostFilm]/Doctor.Who.S05E02.mka", "Доктор Кто||5|2"),
            ("Сериал/Season 1/01 - 24 часа.mkv", "Сериал||1|1"),
            ("Black.Mirror.S04E03.Crocodile.srt", "Black Mirror||4|3"),
            ("Fargo.S02.1080p.BluRay/Fargo.S02E04.mkv", "Fargo||2|4"),
            ("Триггер (2018) WEB-DL 1080p/Триггер.s01e07.WEB-DL.1080p.mkv", "Триггер|2018|1|7"),
            ("Dark/S1/E03.mkv", "Dark||1|3"),
            ("The 100/The.100.S01E02.mkv", "The 100||1|2"),
            ("Игра престолов/Сезон 8/Game of Thrones - s08e03 [1080p] LostFilm.mkv", "Игра престолов||8|3"),
            ("Lost - Season 2 - Episode 5.mkv", "Lost||2|5"),
        ],
    );
}

#[test]
fn anime() {
    check(
        Hint::Anime,
        &[
            ("[SubsPlease] Sousou no Frieren - 07 (1080p) [ABCD1234].mkv", "Sousou no Frieren|||7"),
            ("[Group] Title - 07 [1080p][HEVC].mkv", "Title|||7"),
            ("[Group] Title S2 - 07v2 [1080p].mkv", "Title||2|7"),
            ("[Group] Title 2nd Season - 07 [720p].mkv", "Title||2|7"),
            ("[Moozzi2] 86 - 07 (BD 1920x1080 x.265 FLACx2).mkv", "86|||7"),
            ("[Erai-raws] 86 - Eighty Six - 03 [1080p].mkv", "86 - Eighty Six|||3"),
            ("Mob Psycho 100 - 05 [BD 1080p].mkv", "Mob Psycho 100|||5"),
            ("Mob Psycho 100/Mob Psycho 100 II - 05.mkv", "Mob Psycho 100 II|||5"),
            ("One Piece/One Piece - 1071 [1080p].mkv", "One Piece|||1071"),
            ("[AniLibria] Наруто [07] [1080p].mkv", "Наруто|||7"),
            ("Станция Сайто/Сезон 2/07. Туннель без света.mkv", "Станция Сайто||2|7"),
            ("Станция Сайто [ТВ-2] [BDRip 1080p]/Saito-eki no Yoru - 07.mkv", "Станция Сайто||2|7"),
            ("Saito-eki/Rus Sound/[AniLibria]/Saito-eki - 07.mka", "Saito-eki|||7"),
            ("Saito-eki/Saito-eki - 07.rus.[Jaskier].mka", "Saito-eki|||7"),
            ("Saito-eki/Subs/Надписи/Saito-eki - 07.ass", "Saito-eki|||7"),
            ("Saito-eki - 07.ru.forced.srt", "Saito-eki|||7"),
            ("Title OVA - 01 [BD].mkv", "Title|||1"),
            ("Title/OVA/01.mkv", "Title|||1"),
            ("Title SP2 [1080p].mkv", "Title||0|2"),
            ("Title - 07.5 [1080p].mkv", "Title||0|7"),
            ("Title_-_12_[1080p]_[AAC].mkv", "Title|||12"),
            ("Title 05 [1080p].mkv", "Title|||5"),
            ("Title.S01E05.1080p.CR.WEB-DL.AAC2.0.H.264-Group.mkv", "Title||1|5"),
            ("Title - S03E01.mkv", "Title||3|1"),
            ("Title Movie - Mugen Ressha-hen (2020) [1080p].mkv", "Title Movie - Mugen Ressha-hen|2020||"),
            ("Атака титанов - Сезон 4 - 05 [1080p].mkv", "Атака титанов||4|5"),
            ("Title - 01-02 [1080p].mkv", "Title|||1,2"),
            ("Наруто [2002]/001. Входит Наруто Узумаки!.mkv", "Наруто|2002||1"),
            ("Title S2 [1080p]/12.mkv", "Title||2|12"),
            ("[Beatrice-Raws] Title [BDRip 1920x1080 HEVC TrueHD]/[Beatrice-Raws] Title 03 [BDRip 1920x1080 HEVC TrueHD].mkv", "Title|||3"),
            ("Клинок, рассекающий демонов (2019)/Season 3/Kimetsu no Yaiba S03E05.mkv", "Клинок, рассекающий демонов|2019|3|5"),
            ("Title (BD 1080p Opus)/Title - 04.mkv", "Title|||4"),
            ("Steins;Gate 0 - 08 [1080p].mkv", "Steins;Gate 0|||8"),
            ("Title [TV] [25 из 25] [2004, BDRip]/Title - 25.mkv", "Title|2004||25"),
            ("Re.Zero.S02E13.mkv", "Re Zero||2|13"),
            ("Title/Specials/01. Пикник.mkv", "Title||0|1"),
            ("[Group] Title - 07 - Имя серии [1080p].mkv", "Title|||7"),
            ("Zom 100 - Bucket List of the Dead - 02.mkv", "Zom 100 - Bucket List of the Dead|||2"),
        ],
    );
}

#[test]
fn release_details() {
    let p = parse("Interstellar.2014.2160p.UHD.BluRay.x265.10bit.HDR.DTS-HD-GROUP.mkv", Hint::Movies);
    assert_eq!((p.height, p.source, p.codec, p.hdr), (Some(2160), Some("BluRay"), Some("hevc"), Some("hdr10")));
    assert_eq!(p.group.as_deref(), Some("GROUP"));
    assert_eq!(p.kind, FileKind::Video);

    let p = parse("Бегущий по лезвию (1982) Final Cut 1080p MVO LostFilm.mkv", Hint::Movies);
    assert_eq!(p.edition.as_deref(), Some("Final Cut"));
    assert_eq!(p.studios, ["LostFilm"]);

    let p = parse("Дюна (2021) {tmdb-438631} {edition-IMAX}/Дюна.2021.WEB-DL.1080p.Rus.Eng.mkv", Hint::Movies);
    assert_eq!((p.ids.tmdb, p.edition.as_deref(), p.confidence), (Some(438_631), Some("IMAX"), 1.0));
    assert_eq!(p.langs, ["ru", "en"]);

    let p = parse("Сталкер (1979) [imdbid-tt0079944].mkv", Hint::Movies);
    assert_eq!(p.ids.imdb.as_deref(), Some("tt0079944"));

    let p = parse("[Moozzi2] 86 - 07 (BD 1920x1080 x.265 FLACx2).mkv", Hint::Anime);
    assert_eq!((p.height, p.source, p.codec, p.absolute), (Some(1080), Some("BluRay"), Some("hevc"), Some(7)));
    assert_eq!(p.group.as_deref(), Some("Moozzi2"));

    let p = parse("Матрица.The.Matrix.1999.mkv", Hint::Movies);
    assert_eq!(p.alt_titles, ["The Matrix"]);
}

#[test]
fn sidecars() {
    let p = parse("Сайто/Rus Sound/[AniLibria]/Title - 07.mka", Hint::Anime);
    assert_eq!(
        (p.kind, p.studios.as_slice(), p.langs.as_slice()),
        (FileKind::Audio, &["AniLibria".to_string()][..], &["ru".to_string()][..])
    );
    // Незнакомая студия внутри папки озвучек
    let p = parse("Сайто/Rus Sound/Новые Голоса/Title - 07.mka", Hint::Anime);
    assert_eq!(p.studios, ["Новые Голоса"]);
    assert_eq!(p.title, "Сайто");
    let p = parse("Title - 07.rus.[Jaskier].mka", Hint::Anime);
    assert_eq!((p.studios.as_slice(), p.langs.as_slice()), (&["Jaskier".to_string()][..], &["ru".to_string()][..]));
    let p = parse("Сайто/Subs/Надписи/Title - 07.ass", Hint::Anime);
    assert!(p.subs_only_forced && p.kind == FileKind::Subtitle);
    let p = parse("Дюна (2021).ru.forced.srt", Hint::Movies);
    assert!(p.subs_only_forced);
    assert_eq!(p.langs, ["ru"]);
    let p = parse("Дюна (2021).en.srt", Hint::Movies);
    assert_eq!((p.subs_only_forced, p.langs.as_slice()), (false, &["en".to_string()][..]));
}

#[test]
fn specials_and_extras() {
    assert_eq!(parse("Title OVA - 01 [BD].mkv", Hint::Anime).special, Some(Special::Ova));
    assert_eq!(parse("Title/OVA/01.mkv", Hint::Anime).special, Some(Special::Ova));
    assert_eq!(parse("Title - 07.5.mkv", Hint::Anime).special, Some(Special::Special));
    assert_eq!(parse("Title Movie (2020).mkv", Hint::Anime).special, Some(Special::Movie));
    assert_eq!(parse("Scary Movie (2000).mkv", Hint::Movies).special, None);
    for (path, want) in [
        ("Дюна (2021)/Trailers/Тизер.mkv", Extra::Trailer),
        ("Дюна (2021)/Дюна-trailer.mkv", Extra::Trailer),
        ("Дюна (2021)/Sample/dune.mkv", Extra::Sample),
        ("Дюна (2021)/dune-sample.mkv", Extra::Sample),
        ("Title/[Group] Title - NCOP1 [1080p].mkv", Extra::Creditless),
        ("Title/Extras/Интервью.mkv", Extra::Other),
        ("Title/Extras/Режиссёр-interview.mkv", Extra::Interview),
        ("Дюна (2021)/Behind The Scenes/Пустыня.mkv", Extra::Behind),
        ("Дюна (2021)/О съёмках/Пустыня.mkv", Extra::Behind),
        ("Дюна (2021)/Deleted Scenes/Ночь.mkv", Extra::Deleted),
        ("Дюна (2021)/Дюна (2021)-deletedscene.mkv", Extra::Deleted),
        ("Дюна (2021)/featurettes/1.mkv", Extra::Featurette),
        ("Дюна (2021)/interviews/1.mkv", Extra::Interview),
        ("Дюна (2021)/shorts/1.mkv", Extra::Short),
        ("Дюна (2021)/Дюна (2021)-short.mkv", Extra::Short),
        ("Дюна (2021)/Дюна.trailer.mkv", Extra::Trailer),
        ("Title/Title PV01.mkv", Extra::Trailer),
    ] {
        assert_eq!(parse(path, Hint::Anime).extra, Some(want), "{path}");
    }
    assert_eq!(parse("Extras/Season 1/Extras.S01E01.mkv", Hint::Series).extra, None);
    assert_eq!(parse("Дюна (2021)/Дюна (2021).mkv", Hint::Movies).extra, None);
    for own in ["The Interview (2014)/The Interview (2014).mkv", "Short Circuit (1986).mkv", "The Big Short (2015).mkv"] {
        assert_eq!(parse(own, Hint::Movies).extra, None, "{own}");
    }
}

#[test]
fn episode_titles() {
    let t = |p, h| parse(p, h).episode_title;
    assert_eq!(t("Сайто/Сезон 2/07. Туннель без света.mkv", Hint::Anime).as_deref(), Some("Туннель без света"));
    assert_eq!(t("Breaking.Bad.S05E14.Ozymandias.1080p.mkv", Hint::Series).as_deref(), Some("Ozymandias"));
    assert_eq!(t("Breaking.Bad.S05E14.1080p.mkv", Hint::Series), None);
}

#[test]
fn confidence_orders() {
    let c = |p, h| parse(p, h).confidence;
    assert!(c("Дюна (2021).mkv", Hint::Movies) > c("Дюна.mkv", Hint::Movies));
    assert!(c("Дюна.mkv", Hint::Movies) < 0.5);
    assert!(c("Title - S01E02.mkv", Hint::Series) > c("Title 02.mkv", Hint::Series));
    assert!(c("Title/random.mkv", Hint::Series) < 0.5);
}

/// Ни один ввод не роняет разбор: случайные склейки опасных кусочков, псевдослучайность своя.
#[test]
fn never_panics() {
    let bits = [
        "S01E",
        "S",
        "E",
        "01",
        "9999999999999",
        "(",
        ")",
        "[",
        "]",
        "{",
        "}",
        "-",
        ".",
        "..",
        " ",
        "_",
        "/",
        "ё",
        "Й",
        "серия",
        "сезон",
        "2019",
        "(2019",
        "x",
        "1x02",
        "🎬",
        "e\u{301}",
        "漢字",
        "\u{0}",
        "\n",
        "tmdb-",
        "{tmdb-99999999999999999999}",
        "1080p",
        ".mkv",
        ".mka",
        ".ass",
        "rus",
        "[LostFilm]",
        "OVA",
        "SP",
        "#",
        "–",
        "\u{a0}",
        "İ",
        "ß",
        "Rus Sound",
        "07.5",
        "S1E2-E",
        "&",
    ];
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x as usize
    };
    for _ in 0..8_000 {
        let n = next() % 12;
        let s: String = (0..n).map(|_| bits[next() % bits.len()]).collect();
        for h in [Hint::Movies, Hint::Series, Hint::Anime] {
            let p = parse(&s, h);
            assert!((0.0..=1.0).contains(&p.confidence));
        }
        let _ = dalycinema_naming::track_info(Some(&s), Some(&s), dalycinema_naming::StudioDict::builtin());
        let _ = dalycinema_naming::similarity(&s, "Матрица 2");
    }
}

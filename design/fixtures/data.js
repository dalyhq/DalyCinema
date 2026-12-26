// Данные для макетов DalyCinema. Все тайтлы, люди, студии анимации и серии вымышлены:
// репозиторий открытый, настоящие постеры и кадры класть в него нельзя.
// Картинки — фотографии Lorem Picsum (picsum.photos, лицензия Unsplash) по постоянным id:
// они играют роль кадров и постеров, пока нет своей медиатеки. Имена студий озвучки — настоящие
// (так их увидит человек в своей медиатеке), это просто подписи дорожек.
(function () {
  const img = (id, w = 1600, h = 900) => `https://picsum.photos/id/${id}/${w}/${h}`;
  // Кадр 16:9, постер 2:3, миниатюра серии 16:9
  const art = (id) => ({
    backdrop: img(id, 1920, 1080),
    still: img(id, 640, 360),
    poster: img(id, 600, 900),
    thumb: img(id, 400, 225),
  });

  const titles = [
    // ——— Сериалы ———
    { id: "northern-light", kind: "series", title: "Северный свет", original: "Northern Light", year: 2025, country: "Норвегия", genres: ["Драма", "Фантастика"], rating: 8.1, age: "16+",
      seasons: 2, episodes: 16, runtime: 52, img: 1022, studio: "Nordlys Pictures",
      overview: "Метеоролог на полярной станции замечает, что северное сияние каждую ночь повторяет один и тот же рисунок. Через неделю на связь выходит станция, закрытая тридцать лет назад." },
    { id: "night-city", kind: "series", title: "Ночной город", original: "Night City", year: 2021, country: "США", genres: ["Криминал", "Триллер"], rating: 7.8, age: "18+",
      seasons: 3, episodes: 30, runtime: 48, img: 274,
      overview: "Ночной таксист становится единственным свидетелем, которому верят обе стороны войны за город." },
    { id: "hotel-midnight", kind: "series", title: "Отель «Полночь»", original: "Hotel Midnight", year: 2024, country: "Великобритания", genres: ["Драма", "Детектив"], rating: 7.5, age: "16+",
      seasons: 1, episodes: 8, runtime: 55, img: 1078,
      overview: "В отеле, где каждую ночь гаснет свет в одном и том же номере, новый ночной портье пытается понять, кто там живёт." },
    { id: "savanna", kind: "series", title: "Дикая планета: Саванна", original: "Wild Planet: Savanna", year: 2023, country: "Великобритания", genres: ["Документальный", "Природа"], rating: 8.9, age: "0+",
      seasons: 1, episodes: 6, runtime: 50, img: 1074,
      overview: "Год из жизни прайда на краю пересыхающей реки — снятый так близко, как ещё не снимали." },
    { id: "canyon", kind: "series", title: "Каньон", original: "Canyon", year: 2022, country: "США", genres: ["Приключения", "Драма"], rating: 7.2, age: "12+",
      seasons: 2, episodes: 18, runtime: 45, img: 177,
      overview: "Спасатели национального парка ищут туристов, которые уходят в каньон и возвращаются не все." },

    // ——— Фильмы ———
    { id: "red-lipstick", kind: "film", title: "Красная помада", original: "Red Lipstick", year: 2023, country: "Франция", genres: ["Нуар", "Триллер"], rating: 7.9, age: "18+",
      runtime: 118, img: 1027, director: "Клэр Дюваль",
      overview: "Певица из ночного клуба узнаёт себя на фотографии с места преступления, сделанной до её рождения." },
    { id: "deep-signal", kind: "film", title: "Сигнал из глубины", original: "Deep Signal", year: 2024, country: "Канада", genres: ["Фантастика", "Триллер"], rating: 7.4, age: "16+",
      runtime: 124, img: 1019, director: "Ной Арсено",
      overview: "Экипаж исследовательского судна ловит сигнал со дна, который отвечает на их вопросы раньше, чем они их задают." },
    { id: "last-car", kind: "film", title: "Последний вагон", original: "Last Car", year: 2025, country: "Южная Корея", genres: ["Триллер", "Боевик"], rating: 8.0, age: "18+",
      runtime: 109, img: 1033, director: "Пак Чон Мин",
      overview: "Ночной поезд метро не останавливается на станциях, а в последнем вагоне едет человек, которого все ищут." },
    { id: "ash-desert", kind: "film", title: "Пустыня Аш", original: "Ash Desert", year: 2024, country: "США", genres: ["Фантастика", "Приключения"], rating: 8.3, age: "12+",
      runtime: 156, img: 184, director: "Мира Солано",
      overview: "Караван переселенцев идёт через пустыню, которая каждую ночь меняет карту." },
    { id: "bench-bay", kind: "film", title: "Скамейка у залива", original: "The Bench by the Bay", year: 2022, country: "Италия", genres: ["Мелодрама"], rating: 7.1, age: "12+",
      runtime: 101, img: 129, director: "Лука Ферри",
      overview: "Двое незнакомцев каждый вечер садятся на одну скамейку и молчат — до вечера, когда один не приходит." },
    { id: "fog-river", kind: "film", title: "Туман над Риверс", original: "Fog over Rivers", year: 2021, country: "Ирландия", genres: ["Мистика", "Детектив"], rating: 6.9, age: "16+",
      runtime: 112, img: 1064, director: "Шивон Кейн",
      overview: "В городке, где туман не рассеивается уже месяц, пропадает почтальон — единственный, кто знал все адреса." },
    { id: "height", kind: "film", title: "Высота", original: "Height", year: 2026, country: "Германия", genres: ["Фантастика", "Драма"], rating: 7.6, age: "12+",
      runtime: 131, img: 1031, director: "Йонас Вебер",
      overview: "Архитектор самой высокой башни мира понимает, что её верхние этажи никто не строил." },
    { id: "alley", kind: "film", title: "Переулок", original: "The Alley", year: 2020, country: "Испания", genres: ["Криминал", "Драма"], rating: 7.3, age: "18+",
      runtime: 97, img: 1047, director: "Хавьер Мора",
      overview: "Одна ночь в переулке старого Мадрида глазами пяти людей, которые не должны были встретиться." },

    // ——— Аниме ———
    { id: "saito", kind: "anime", title: "Станция Сайто", original: "Saitō-eki no Yoru", native: "斎藤駅の夜", year: 2023, country: "Япония", genres: ["Мистика", "Драма", "Повседневность"], rating: 8.6, age: "16+",
      format: "ТВ", seasons: 2, episodes: 24, runtime: 24, img: 242, studio: "Studio Kawara",
      overview: "Последний поезд с пригородной станции Сайто каждую ночь увозит одного пассажира, которого утром никто не помнит. Школьница Мио помнит всех." },
    { id: "bridge-aoi", kind: "anime", title: "Мост над Аои", original: "Aoi no Hashi", native: "葵の橋", year: 2024, country: "Япония", genres: ["Романтика", "Драма"], rating: 8.2, age: "12+",
      format: "ТВ", seasons: 1, episodes: 13, runtime: 24, img: 249, studio: "Hoshizora",
      overview: "Двое студентов переписываются через записки на перилах моста, не зная, что живут в разных годах." },
    { id: "ring-of-light", kind: "anime", title: "Кольцо света", original: "Hikari no Wa", native: "光の輪", year: 2025, country: "Япония", genres: ["Фантастика", "Меха", "Экшен"], rating: 7.9, age: "16+",
      format: "ТВ", seasons: 1, episodes: 12, runtime: 24, img: 1079, studio: "Studio Kawara",
      overview: "Пилоты орбитального кольца защищают последний город Земли от того, что приходит из тени планеты." },
    { id: "sakura-fog", kind: "anime", title: "Сакура в тумане", original: "Kiri no Sakura", native: "霧の桜", year: 2022, country: "Япония", genres: ["Повседневность", "Комедия"], rating: 7.7, age: "6+",
      format: "ТВ", seasons: 2, episodes: 24, runtime: 24, img: 257, studio: "Mochi Works",
      overview: "Кафе у канала, три подруги и весна, которая в этом году решила не заканчиваться." },
    { id: "kodama-forest", kind: "anime", title: "Лес Кодама", original: "Kodama no Mori", native: "木霊の森", year: 2020, country: "Япония", genres: ["Фэнтези", "Приключения"], rating: 8.4, age: "12+",
      format: "Фильм", runtime: 108, img: 1021, studio: "Hoshizora",
      overview: "Девочка уходит в туманный лес за потерянным эхом и находит город, где живут все сказанные однажды слова." },
  ];
  for (const t of titles) Object.assign(t, art(t.img));
  const byId = Object.fromEntries(titles.map((t) => [t.id, t]));

  // ——— Подробности «Станции Сайто»: страница тайтла и плеер ———
  const saito = {
    id: "saito",
    staff: [
      { role: "Режиссёр", name: "Харуто Иноуэ" }, { role: "Сценарий", name: "Аой Мацуда" },
      { role: "Дизайн персонажей", name: "Рэн Окада" }, { role: "Музыка", name: "Юки Танабэ" },
      { role: "Студия", name: "Studio Kawara" },
    ],
    cast: [
      { character: "Мио Сайто", actor: "Хана Като", img: 1005 }, { character: "Тацуя Мори", actor: "Кайто Ямада", img: 203 },
      { character: "Смотритель", actor: "Дзюн Ито", img: 22 }, { character: "Рин", actor: "Сора Нисида", img: 1011 },
    ],
    // Франшиза: порядок выхода и хронологический порядок отличаются
    franchise: [
      { id: "s1", label: "1 сезон", format: "ТВ", year: 2023, episodes: 12, img: 242, release: 1, chrono: 2, watched: 12 },
      { id: "ova", label: "Перед рассветом", format: "OVA", year: 2024, episodes: 1, img: 220, release: 2, chrono: 1, watched: 1 },
      { id: "s2", label: "2 сезон", format: "ТВ", year: 2025, episodes: 12, img: 227, release: 3, chrono: 3, watched: 6 },
      { id: "film", label: "Последний рейс", format: "Фильм", year: 2026, episodes: 1, img: 117, release: 4, chrono: 4, watched: 0, upcoming: true },
    ],
    season: 2,
    episodes: [
      { n: 1, title: "Тот, кто остался", runtime: 24, img: 227, watched: true },
      { n: 2, title: "Расписание без номеров", runtime: 24, img: 232, watched: true },
      { n: 3, title: "Перрон под снегом", runtime: 24, img: 1036, watched: true },
      { n: 4, title: "Голоса из радиорубки", runtime: 24, img: 1078, watched: true },
      { n: 5, title: "Кто купил билет", runtime: 24, img: 1033, watched: true },
      { n: 6, title: "Семь минут тишины", runtime: 24, img: 1064, watched: true },
      { n: 7, title: "Туннель без света", runtime: 24, img: 117, progress: 0.07, current: true },
      { n: 8, title: "Станция, которой нет", runtime: 24, img: 220, recap: true },
      { n: 9, title: "Мио и смотритель", runtime: 24, img: 1021 },
      { n: 10, title: "Обратный поезд", runtime: 24, img: 249 },
      { n: 11, title: "Все пассажиры", runtime: 24, img: 257 },
      { n: 12, title: "Последний рейс", runtime: 27, img: 1022, noOpening: true },
    ],
    // Дорожки собраны из разных источников: видео одно, озвучки — от разных студий
    audio: [
      { id: "jaskier", lang: "Русский", studio: "Jaskier", type: "Многоголосая", codec: "E-AC-3", channels: "5.1", source: "отдельный файл .mka", preferred: true },
      { id: "anilibria", lang: "Русский", studio: "AniLibria", type: "Многоголосая", codec: "AAC", channels: "2.0", source: "в релизе" },
      { id: "studioband", lang: "Русский", studio: "StudioBand", type: "Многоголосая", codec: "AAC", channels: "2.0", source: "отдельный файл .mka", offset: "+120 мс" },
      { id: "ja", lang: "Японский", studio: "Оригинал", type: "Оригинал", codec: "FLAC", channels: "2.0", source: "в релизе" },
    ],
    subtitles: [
      { id: "off", label: "Выключены" },
      { id: "signs", lang: "Русский", label: "Надписи и песни", format: "ASS", note: "со стилями" },
      { id: "full", lang: "Русский", label: "Полные", format: "ASS", note: "со стилями" },
      { id: "en", lang: "English", label: "Full", format: "SRT" },
    ],
    versions: [
      { id: "bd", label: "1080p BluRay", codec: "HEVC 10-bit", size: "1,4 ГБ", group: "Kawa-Subs", selected: true },
      { id: "web", label: "1080p WEB-DL", codec: "AVC", size: "1,3 ГБ", group: "Erai" },
      { id: "720", label: "720p WEB-DL", codec: "AVC", size: "650 МБ", group: "Erai" },
    ],
    // Отметки серии 2×07 (секунды): опенинг найден по совпадению с другими сериями
    markers: [
      { type: "recap", label: "Пересказ", start: 0, end: 52, confidence: "высокая" },
      { type: "opening", label: "Опенинг", start: 58, end: 148, confidence: "высокая" },
      { type: "ending", label: "Эндинг", start: 1310, end: 1400, confidence: "средняя" },
      { type: "preview", label: "Анонс", start: 1400, end: 1450, confidence: "высокая" },
    ],
    episodeDuration: 1450,
    position: 92,
  };

  const continueWatching = [
    { id: "saito", label: "2 сезон · 7 серия", sub: "Туннель без света", progress: 0.07, left: "осталось 22 мин", img: 117 },
    { id: "northern-light", label: "1 сезон · 4 серия", sub: "Тишина в эфире", progress: 0.38, left: "осталось 32 мин", img: 1022 },
    { id: "red-lipstick", label: "Фильм", sub: "Красная помада", progress: 0.72, left: "осталось 33 мин", img: 1027 },
    { id: "night-city", label: "3 сезон · 2 серия", sub: "Пятый пассажир", progress: 0.15, left: "осталось 41 мин", img: 274 },
    { id: "sakura-fog", label: "2 сезон · 3 серия", sub: "Дождь по расписанию", progress: 0.55, left: "осталось 11 мин", img: 257 },
  ];

  // Полки главной: у каждой есть объяснение, почему она здесь
  const shelves = [
    { id: "for-you", title: "Для вас", reason: "По тому, что вы досматриваете до конца", items: ["last-car", "ash-desert", "ring-of-light", "hotel-midnight", "deep-signal", "bridge-aoi", "height"] },
    { id: "because-saito", title: "Потому что вы смотрите «Станцию Сайто»", reason: "Тихая мистика и ночные города", items: ["kodama-forest", "fog-river", "hotel-midnight", "bridge-aoi", "northern-light", "alley"] },
    { id: "anime-season", title: "Аниме этого сезона", reason: "Осень 2026 · выходят сейчас", items: ["ring-of-light", "saito", "sakura-fog", "bridge-aoi", "kodama-forest"] },
    { id: "added", title: "Недавно добавлено", reason: "За последнюю неделю", items: ["height", "savanna", "canyon", "bench-bay", "alley", "deep-signal"] },
    { id: "gems", title: "Скрытые жемчужины", reason: "Высокие оценки, мало кто видел", items: ["fog-river", "bench-bay", "savanna", "alley", "kodama-forest"] },
  ];

  const spotlight = { id: "northern-light", reason: "Новый сезон · все 8 серий уже на сервере", tagline: "Сияние помнит то, что забыли люди." };

  const nav = [
    { id: "home", label: "Главная", icon: "house" },
    { id: "search", label: "Поиск", icon: "magnifying-glass" },
    { id: "films", label: "Фильмы", icon: "film-slate" },
    { id: "series", label: "Сериалы", icon: "television-simple" },
    { id: "anime", label: "Аниме", icon: "sparkle" },
    { id: "library", label: "Медиатека", icon: "books" },
    { id: "downloads", label: "Загрузки", icon: "download-simple" },
  ];

  const user = { name: "Мира", initial: "М", profile: "Основной профиль" };

  window.DC = { img, titles, byId, saito, continueWatching, shelves, spotlight, nav, user };
})();

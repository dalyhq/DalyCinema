// DalyCinema — направление Б «Афиша».
// Живой прототип: #home, #title, #player. Данные — design/fixtures/data.js (window.DC).
// Характер — типографика афиши; устройство экранов — проверенные паттерны Netflix, Apple TV, Prime Video, Crunchyroll, Jellyfin.
(() => {
  "use strict";
  const D = window.DC;
  const S = D.saito;
  const T = D.byId.saito;

  // ---------- Утилиты ----------
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  const icon = (name, o = {}) => `<i class="${o.fill ? "ph-fill" : o.bold ? "ph-bold" : "ph"} ph-${name}" aria-hidden="true"></i>`;
  const GLYPH = `<svg class="glyph" viewBox="0 0 100 100" aria-hidden="true"><g fill="currentColor" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="M19 25V75" fill="none" stroke-width="10.5"/><path d="M35 31V69L66 50Z" stroke-width="8"/><circle cx="82" cy="50" r="7.5" stroke="none"/></g></svg>`;
  const pad2 = (n) => String(n).padStart(2, "0");
  const fmt = (sec) => {
    sec = Math.max(0, Math.floor(sec));
    const h = Math.floor(sec / 3600), m = Math.floor((sec % 3600) / 60), s = sec % 60;
    return (h ? `${h}:${pad2(m)}` : `${m}`) + `:${pad2(s)}`;
  };
  const fmtMin = (min) => (min >= 60 ? `${Math.floor(min / 60)} ч${min % 60 ? ` ${min % 60} мин` : ""}` : `${min} мин`);
  const plural = (n, [one, few, many]) => {
    const a = n % 10, b = n % 100;
    return a === 1 && b !== 11 ? one : a >= 2 && a <= 4 && (b < 12 || b > 14) ? few : many;
  };
  const rating = (r) => r.toFixed(1).replace(".", ",");
  const isFilm = (t) => t.kind === "film" || t.format === "Фильм";
  const kindLabel = (t) => (t.kind === "film" ? "Фильм" : t.kind === "series" ? "Сериал" : "Аниме");
  const metaLine = (t) => [t.year, t.country, isFilm(t) ? fmtMin(t.runtime) : `${t.runtime} мин × ${t.episodes}`, t.age].filter(Boolean).join(" · ");
  const today = new Intl.DateTimeFormat("ru-RU", { weekday: "long", day: "numeric", month: "long" }).format(new Date());
  const initials = (name) => name.split(" ").map((w) => w[0]).slice(0, 2).join("");

  const phoneMQ = matchMedia("(max-width: 720px)");
  const isPhone = () => phoneMQ.matches;
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");

  // 1 сезон в данных не расписан — названия и описания серий придуманы здесь
  const S1 = [
    ["Последний поезд", "Мио каждый вечер провожает последний поезд и впервые замечает, что в нём всегда едет один пассажир."],
    ["Девочка на перроне", "На перроне появляется девочка, которую, кроме Мио, никто не видит."],
    ["Билет без даты", "Мио находит билет без даты и времени — и турникет его принимает."],
    ["Смотритель", "Знакомство со смотрителем станции, который помнит каждый поезд с 1989 года."],
    ["Список пассажиров", "Тацуя предлагает вести список пассажиров. Список выходит длиннее, чем жителей в городе."],
    ["Дождь над рельсами", "В дождливую ночь поезд задерживается, и Мио успевает заговорить с пассажиром."],
    ["Голос в репродукторе", "Репродуктор объявляет станцию, которой нет в расписании."],
    ["Утро без Таро", "Утром никто в классе не помнит Таро. Кроме Мио."],
    ["Вагон номер ноль", "Мио пробирается в нулевой вагон, который всегда идёт пустым."],
    ["Кто помнит", "Мио ищет тех, кто тоже помнит пропавших, и находит Тацую."],
    ["Расписание", "Смотритель показывает старое расписание: у последнего поезда нет конечной."],
    ["Сайто, конечная", "Финал сезона: Мио садится в последний поезд."],
  ];
  const S1_IMG = [242, 220, 232, 1033, 1078, 1064, 227, 1021, 117, 249, 257, 1022];
  const S2_DESC = [
    "Мио возвращается на станцию и замечает, что одна скамейка на перроне всегда занята.",
    "На табло появляется рейс без номера. Тацуя выясняет, кто его объявляет.",
    "Снег засыпает пути, но последний поезд всё равно приходит минута в минуту.",
    "В заброшенной радиорубке Мио слышит голос, который зовёт её по имени.",
    "В кассе находят корешок билета, проданного тридцать лет назад на сегодняшнее число.",
    "Каждую ночь в 23:53 станция замолкает. Мио остаётся на перроне до конца.",
    "Поезд впервые останавливается в туннеле. Мио выходит из вагона искать машиниста.",
    "Тацуя находит на старой карте станцию между Сайто и городом. В начале — пересказ.",
    "Смотритель рассказывает, почему никогда не садится в последний поезд.",
    "Поезд идёт в обратную сторону и привозит пассажира, которого все забыли.",
    "Мио составляет список всех, кого увёз поезд, и находит в нём своё имя.",
    "Финал сезона — без опенинга и на три минуты длиннее.",
  ];
  const SEASONS = {
    1: { year: 2023, episodes: S1.map(([title, desc], i) => ({ n: i + 1, title, desc, runtime: 24, img: S1_IMG[i], watched: true, noOpening: i === 0 })) },
    // Серии 11–12 вышли недавно: озвучки Jaskier ещё нет — играет следующая по приоритету
    2: { year: 2025, episodes: S.episodes.map((e, i) => ({ ...e, desc: S2_DESC[i], dub: e.n >= 11 ? "AniLibria" : null })) },
  };
  const BILLING = "Nordlys Pictures представляет · сериал «Северный свет» · режиссёр Ингрид Хауге · в ролях Сигрид Хольм, Эйвинд Лунде, Маргрете Ос, Тур Энгер · оператор Лейф Нюгорд · музыка Тур Бьёрнстад · сценарий Ингрид Хауге и Карл Вик · 2 сезона · 16 серий · 2025";
  const LINES = { full: "— Ты тоже его видишь? Поезд без огней.", en: "— You see it too? The train with no lights." };
  const SPEEDS = [0.75, 1, 1.25, 1.5, 2];
  const speedLabel = (v) => `${String(v).replace(".", ",")}×`;
  const SKIP_SHOW = 8; // столько секунд кнопка пропуска видна сама, дальше — вместе с управлением
  const NEXT_COUNT = 10; // обратный отсчёт до следующей серии

  // ---------- Состояние ----------
  const state = {
    route: "home",
    season: S.season,
    order: "release",
    audio: S.audio.find((a) => a.preferred).id,
    subs: "signs",
    version: S.versions.find((v) => v.selected).id,
    offsets: Object.fromEntries(S.audio.map((a) => [a.id, a.offset ? parseInt(a.offset.replace(/[^\d]/g, ""), 10) * (/^[−-]/.test(a.offset.trim()) ? -1 : 1) : 0])),
    tracksOpen: false,
    pSeason: 2,
    ep: 7,
    pos: S.position,
    playing: true,
    speed: 1,
    volume: 0.8,
    muted: false,
    panel: null,
    idle: false,
    credits: null, // «Смотреть титры» для этой серии — отсчёт не идёт
    list: new Set(),
    liked: new Set(),
    hiddenCW: new Set(),
  };

  const curEp = () => SEASONS[state.pSeason].episodes.find((e) => e.n === state.ep);
  const epKey = () => `${state.pSeason}-${state.ep}`;
  const epDur = (ep) => (ep.runtime === 24 ? S.episodeDuration : ep.runtime * 60 + 10);
  const markersFor = (ep) => {
    const dur = epDur(ep);
    const list = [];
    if (ep.recap || (state.pSeason === 2 && ep.n === 7)) list.push({ type: "recap", label: "Пересказ", start: 0, end: 52 });
    if (!ep.noOpening) list.push({ type: "opening", label: "Опенинг", start: 58, end: 148 });
    list.push({ type: "ending", label: "Эндинг", start: dur - 140, end: dur - 50 });
    list.push({ type: "preview", label: "Анонс", start: dur - 50, end: dur });
    return list;
  };
  const audioById = (id) => S.audio.find((a) => a.id === id);
  const subsById = (id) => S.subtitles.find((s) => s.id === id);
  const versionById = (id) => S.versions.find((v) => v.id === id);
  const offsetLabel = (ms) => (ms === 0 ? "0 мс" : `${ms > 0 ? "+" : "−"}${Math.abs(ms)} мс`);
  const nextEp = () => SEASONS[state.pSeason].episodes.find((e) => e.n === state.ep + 1);

  // ---------- Общие компоненты ----------
  const Logo = () => `<a class="logo" href="#home" aria-label="DalyCinema — главная">${GLYPH}<span>DalyCinema</span></a>`;

  // Верхняя навигация (Netflix, Prime Video): одна строка, одинаковая на всех экранах; поиск — в один клик
  function Masthead(active) {
    const items = D.nav.filter((n) => n.id !== "search");
    return `<header class="mast"><div class="wrap mast__in">
      ${Logo()}
      <nav class="mast__nav" aria-label="Разделы">${items.map((n) => {
        const href = n.id === "home" ? "#home" : n.id === "anime" ? "#title" : "#";
        return `<a href="${href}" class="mast__link${n.id === active ? " is-active" : ""}"${href === "#" ? ' data-act="soon"' : ""}${n.id === active ? ' aria-current="page"' : ""}>${n.label}</a>`;
      }).join("")}</nav>
      <div class="mast__tools">
        <button class="search" data-act="soon" data-msg="Поиск в макете не собран">${icon("magnifying-glass")}<span>Фильм, сериал, актёр</span><kbd>⌘K</kbd></button>
        <button class="avatar" data-act="soon" data-msg="Профили в макете не собраны" aria-label="Профиль: ${D.user.name}">${D.user.initial}</button>
      </div>
    </div></header>`;
  }

  function StatusBar() {
    return `<div class="ios-status" aria-hidden="true"><span>9:41</span><span class="ios-status__icons">
      <svg width="18" height="12" viewBox="0 0 18 12"><rect x="0" y="8" width="3" height="4" rx="1" fill="currentColor"/><rect x="5" y="5.5" width="3" height="6.5" rx="1" fill="currentColor"/><rect x="10" y="3" width="3" height="9" rx="1" fill="currentColor"/><rect x="15" y="0" width="3" height="12" rx="1" fill="currentColor"/></svg>
      <svg width="16" height="12" viewBox="0 0 16 12"><path d="M8 11.5 5.6 9a3.4 3.4 0 0 1 4.8 0Z" fill="currentColor"/><path d="M3.3 6.8a6.6 6.6 0 0 1 9.4 0l-1.2 1.2a4.9 4.9 0 0 0-7 0Z" fill="currentColor"/><path d="M1 4.5a9.9 9.9 0 0 1 14 0l-1.2 1.2a8.2 8.2 0 0 0-11.6 0Z" fill="currentColor"/></svg>
      <svg width="27" height="13" viewBox="0 0 27 13"><rect x=".5" y=".5" width="23" height="12" rx="3.5" fill="none" stroke="currentColor" opacity=".4"/><rect x="2" y="2" width="20" height="9" rx="2" fill="currentColor"/><path d="M25 4.5v4a2 2 0 0 0 0-4Z" fill="currentColor" opacity=".45"/></svg>
    </span></div>`;
  }

  function TabBar(active) {
    const tabs = [
      { id: "home", label: "Главная", icon: "house", href: "#home" },
      { id: "search", label: "Поиск", icon: "magnifying-glass" },
      { id: "anime", label: "Аниме", icon: "sparkle", href: "#title" },
      { id: "library", label: "Медиатека", icon: "books" },
      { id: "downloads", label: "Загрузки", icon: "download-simple" },
    ];
    return `<nav class="tabbar" aria-label="Разделы"><div class="tabbar__row">${tabs.map((t) => `<a class="tabbar__item${t.id === active ? " is-active" : ""}" href="${t.href ?? "#"}"${t.href ? "" : ' data-act="soon"'}${t.id === active ? ' aria-current="page"' : ""}>${icon(t.icon, { fill: t.id === active })}<span>${t.label}</span></a>`).join("")}</div></nav>
    <div class="home-ind" aria-hidden="true"></div>`;
  }

  function Shell(page, o) {
    if (isPhone()) {
      return `<div class="phone phone--${o.route}">${StatusBar()}<main class="ph-main" id="main">${page}</main>${o.tabs === false ? "" : TabBar(o.tab)}</div>`;
    }
    return `<div class="desk desk--${o.route}">${o.mast === false ? "" : Masthead(o.tab)}<main id="main">${page}</main></div>`;
  }

  const SecHead = (no, title, reason, extra = "") => `<header class="sh"><span class="sh__no">${no}</span><div class="sh__text"><h2>${title}</h2>${reason ? `<p>${reason}</p>` : ""}</div>${extra}</header>`;
  // Заголовок полки: «Все» и стрелки (на компьютере); на телефоне ряд листается пальцем
  const RowTools = (more = "Все", msg = "Полный список в макете не собран") => `<div class="sh__tools">
      ${more ? `<a class="more" ${soonAttrs(msg)}>${more}${icon("caret-right", { bold: true })}</a>` : ""}
      <span class="arrows"><button class="arr" data-act="scroll" data-dir="-1" aria-label="Листать назад">${icon("caret-left", { bold: true })}</button><button class="arr" data-act="scroll" data-dir="1" aria-label="Листать вперёд">${icon("caret-right", { bold: true })}</button></span>
    </div>`;

  const soonAttrs = (msg) => `href="#" data-act="soon" data-msg="${esc(msg)}"`;
  const titleLink = (t) => (t.id === "saito" ? 'href="#title"' : soonAttrs(`Страница в макете собрана только для «${T.title}»`));

  function Segmented(name, value, options, label) {
    return `<div class="seg" role="radiogroup" aria-label="${label}">${options.map((o) => `<button class="seg__item" role="radio" aria-checked="${o.v === value}" data-act="${name}" data-v="${o.v}">${o.label}</button>`).join("")}</div>`;
  }

  // ---------- Главная ----------
  // Герой-баннер (Netflix, Apple TV): кадр, название, одна строка причины, «Смотреть» + «Подробнее»
  function Hero() {
    const t = D.byId[D.spotlight.id];
    const phone = isPhone();
    return `<section class="hero">
      ${phone ? `<p class="kicker wrap"><span class="lamp"></span>Сегодня в зале<span class="kicker__rule"></span></p>` : ""}
      <div class="hero__frame">
        <div class="hero__media" aria-hidden="true"><img src="${phone ? t.poster : t.backdrop}" alt="" width="${phone ? 600 : 1920}" height="${phone ? 900 : 1080}"></div>
        <div class="wrap hero__in">
          ${phone ? "" : `<p class="kicker"><span class="lamp"></span>Сегодня в зале<span class="kicker__rule"></span><span class="kicker__date">${today}</span></p>`}
          <div class="hero__body">
            <p class="hero__present">${t.studio} представляет</p>
            <h1 class="display hero__title">${t.title}</h1>
            <p class="hero__reason"><span class="lamp"></span>${D.spotlight.reason}</p>
            <p class="hero__meta">${kindLabel(t)} · ${metaLine(t)} · <b>${rating(t.rating)}</b></p>
            <div class="actions">
              <button class="btn btn--primary" data-act="soon" data-msg="Плеер в макете собран для «Станции Сайто»">${icon("play", { fill: true })}<span>Смотреть 1×04</span></button>
              <button class="btn btn--glass" data-act="soon" data-msg="Страница «Северного света» в макете не собрана">${icon("info")}<span>Подробнее</span></button>
            </div>
            ${phone ? "" : `<p class="billing">${BILLING}</p>`}
          </div>
        </div>
      </div>
    </section>`;
  }

  function ContinueCard(c) {
    const t = D.byId[c.id];
    const attrs = c.id === "saito" ? 'href="#player" data-act="watch"' : soonAttrs("Плеер в макете собран для «Станции Сайто»");
    return `<div class="cw" data-card="cw" data-id="${c.id}">
      <a class="cw__img" ${attrs} aria-label="Продолжить «${esc(t.title)}», ${c.label}"><img src="${D.img(c.img, 640, 360)}" alt="" width="640" height="360"><span class="cw__bar"><i style="width:${Math.round(c.progress * 100)}%"></i></span><span class="cw__play">${icon("play", { fill: true })}</span></a>
      <div class="cw__meta">
        <a class="cw__text" ${attrs} tabindex="-1"><b>${t.title}</b><span>${isFilm(t) ? "Фильм" : c.label}</span><span class="cw__left">${c.left}</span></a>
        <button class="cw__more" data-act="menu" data-kind="cw" data-id="${c.id}" aria-label="Ещё: «${esc(t.title)}»" aria-haspopup="menu">${icon("dots-three", { bold: true })}</button>
      </div>
    </div>`;
  }

  // Постер 2:3; на компьютере наведение показывает быстрые действия и две строки описания,
  // на телефоне то же — долгим нажатием (лист снизу). Без наведения карточка работает как ссылка.
  function PosterCard(t) {
    const inList = state.list.has(t.id), liked = state.liked.has(t.id);
    const play = t.id === "saito" ? 'data-act="watch"' : 'data-act="soon" data-msg="Плеер в макете собран для «Станции Сайто»"';
    return `<div class="pc" data-card="pc" data-id="${t.id}">
      <div class="pc__media">
        <a class="pc__img" ${titleLink(t)} aria-label="${esc(t.title)}"><img src="${t.poster}" alt="" width="600" height="900"><span class="pc__kind">${kindLabel(t)}</span></a>
        <div class="pc__quick">
          <div class="pc__btns">
            <button class="qbtn qbtn--play" ${play} aria-label="Смотреть «${esc(t.title)}»">${icon("play", { fill: true })}</button>
            <button class="qbtn${inList ? " is-on" : ""}" data-act="toggle-list" data-id="${t.id}" aria-pressed="${inList}" aria-label="${inList ? "Убрать из списка" : "В список"}">${icon(inList ? "check" : "plus", { bold: true })}</button>
            <button class="qbtn${liked ? " is-on" : ""}" data-act="toggle-like" data-id="${t.id}" aria-pressed="${liked}" aria-label="Нравится">${icon("thumbs-up", { fill: liked, bold: !liked })}</button>
          </div>
          <p class="pc__qmeta">${t.year} · ${t.genres[0]} · ${t.age}</p>
          <p class="pc__qtext">${t.overview}</p>
        </div>
      </div>
      <a class="pc__title" ${titleLink(t)} tabindex="-1">${t.title}</a>
      <span class="pc__meta"><span>${t.year} · ${t.genres[0]}</span><span class="pc__rate">${rating(t.rating)}</span></span>
    </div>`;
  }

  // Топ сезона — ряд с крупными номерами (Netflix «Топ-10»), номера — дисплейным шрифтом афиши
  function TopShelf(sh, no) {
    const items = sh.items.map((id) => D.byId[id]);
    return `<section class="sec wrap">${SecHead(no, sh.title, sh.reason, RowTools("Весь сезон", "Раздел «Аниме» в макете не собран"))}
      <ol class="row row--top">${items.map((t, i) => `<li class="top" data-card="pc" data-id="${t.id}"><a class="top__link" ${titleLink(t)}>
        <span class="top__no" aria-hidden="true">${i + 1}</span>
        <span class="top__img"><img src="${t.poster}" alt="" width="600" height="900"></span>
        <span class="top__text"><b>${t.title}</b><span>${t.studio} · ${t.format}${t.episodes ? ` · ${t.episodes} ${plural(t.episodes, ["серия", "серии", "серий"])}` : ""}</span></span>
      </a></li>`).join("")}</ol>
    </section>`;
  }

  function Shelf(sh, no) {
    if (sh.id === "anime-season") return TopShelf(sh, no);
    const items = sh.items.map((id) => D.byId[id]);
    return `<section class="sec wrap">${SecHead(no, sh.title, sh.reason, RowTools())}
      <div class="row row--posters">${items.map(PosterCard).join("")}</div>
    </section>`;
  }

  function Home() {
    const phoneHead = isPhone() ? `<header class="ph-head">${Logo()}<span class="ph-head__tools"><a class="ibtn ibtn--lg" ${soonAttrs("Поиск в макете не собран")} aria-label="Поиск">${icon("magnifying-glass")}</a><button class="avatar" data-act="soon" data-msg="Профили в макете не собраны" aria-label="Профиль: ${D.user.name}">${D.user.initial}</button></span></header>` : "";
    const cw = D.continueWatching.filter((c) => !state.hiddenCW.has(c.id));
    return `${phoneHead}${Hero()}
      ${cw.length ? `<section class="sec sec--first wrap">${SecHead("01", "Продолжить просмотр", "С того места, где вы остановились", RowTools(""))}
        <div class="row row--cw">${cw.map(ContinueCard).join("")}</div>
      </section>` : ""}
      ${D.shelves.map((sh, i) => Shelf(sh, pad2(i + (cw.length ? 2 : 1)))).join("")}
      <footer class="foot wrap"><span>${GLYPH}DalyCinema</span><span>Сервер «Дом» · 1 248 тайтлов · 6,2 ТБ</span></footer>`;
  }

  // ---------- Страница тайтла ----------
  function EpisodeRow(e, season) {
    const isCurrent = season === 2 && e.current;
    const tags = [];
    if (isCurrent) tags.push(`<span class="tag tag--amber">Вы здесь · ${fmt(S.position)}</span>`);
    else if (e.watched) tags.push(`<span class="tag">${icon("check", { bold: true })}Просмотрено</span>`);
    // Значки как у Crunchyroll: есть ли озвучка (и чья) и субтитры
    const dub = e.dub ?? audioById(state.audio).studio;
    tags.push(`<span class="tag" title="Озвучка">${icon("microphone")}${dub}</span>`, `<span class="tag tag--subs" title="Субтитры">${icon("subtitles")}Субтитры</span>`);
    if (e.recap) tags.push(`<span class="tag">Пересказ</span>`);
    if (e.noOpening) tags.push(`<span class="tag">Без опенинга</span>`);
    const progress = isCurrent ? e.progress : e.watched ? 1 : 0;
    return `<li><button class="ep${isCurrent ? " is-current" : ""}${e.watched && !isCurrent ? " is-watched" : ""}" data-act="ep" data-s="${season}" data-v="${e.n}" aria-label="${season} сезон, ${e.n} серия: ${esc(e.title)}">
      <span class="ep__no">${pad2(e.n)}</span>
      <span class="ep__img"><img src="${D.img(e.img, 400, 225)}" alt="" width="400" height="225">${progress ? `<span class="ep__bar"><i style="width:${Math.max(progress * 100, 3)}%"></i></span>` : ""}<span class="ep__play">${icon("play", { fill: true })}</span></span>
      <span class="ep__text"><span class="ep__head"><b>${e.title}</b><span class="ep__dur">${e.runtime} мин</span></span><span class="ep__desc">${e.desc}</span><span class="ep__meta">${tags.join("")}</span></span>
    </button></li>`;
  }

  function Franchise() {
    const key = state.order === "release" ? "release" : "chrono";
    const list = [...S.franchise].sort((a, b) => a[key] - b[key]);
    const status = (f) => (f.upcoming ? "Выйдет в 2026" : f.watched >= f.episodes ? "Просмотрено" : f.watched > 0 ? `${f.watched} из ${f.episodes}` : "Не начато");
    const what = (f) => (f.format === "Фильм" ? "полный метр" : `${f.episodes} ${plural(f.episodes, ["серия", "серии", "серий"])}`);
    return `<ol class="fr">${list.map((f, i) => `<li class="fr__item${f.upcoming ? " is-upcoming" : ""}${f.watched > 0 && f.watched < f.episodes ? " is-progress" : ""}">
        <span class="fr__no">${i + 1}</span>
        <span class="fr__img"><img src="${D.img(f.img, 480, 270)}" alt="" width="480" height="270"></span>
        <span class="fr__text"><b>${f.label}</b><span>${f.format} · ${f.year} · ${what(f)}</span><span class="fr__state">${status(f)}</span></span>
      </li>`).join("")}</ol>
      <p class="note">${state.order === "release" ? "Так франшиза выходила в Японии. В хронологии сюжета OVA «Перед рассветом» идёт первой — это предыстория." : "Хронология сюжета — по официальному таймлайну студии. Порядки, которые советует сообщество, появятся отдельно и будут подписаны."}</p>`;
  }

  function AudioRow(a, compact = false) {
    const on = state.audio === a.id;
    const off = state.offsets[a.id];
    return `<li><button class="trow${on ? " is-on" : ""}" data-act="audio" data-v="${a.id}" role="radio" aria-checked="${on}">
      <span class="trow__radio"></span>
      <span class="trow__main"><b>${a.studio}</b><span>${a.lang} · ${a.type.toLowerCase()}</span></span>
      <span class="trow__tech">${a.codec} ${a.channels}</span>
      ${compact ? "" : `<span class="trow__src">${a.source}${off ? ` · сдвиг ${offsetLabel(off)}` : ""}</span>`}
    </button></li>`;
  }

  function SubsRow(s) {
    const on = state.subs === s.id;
    return `<li><button class="trow${on ? " is-on" : ""}" data-act="subs" data-v="${s.id}" role="radio" aria-checked="${on}">
      <span class="trow__radio"></span>
      <span class="trow__main"><b>${s.lang ? s.label : "Без субтитров"}</b><span>${s.lang ?? "только звук"}</span></span>
      <span class="trow__tech">${s.format ?? ""}</span>
      <span class="trow__src">${s.note ?? ""}</span>
    </button></li>`;
  }

  function VersionRow(v) {
    const on = state.version === v.id;
    return `<li><button class="trow${on ? " is-on" : ""}" data-act="version" data-v="${v.id}" role="radio" aria-checked="${on}"><span class="trow__radio"></span><span class="trow__main"><b>${v.label}</b><span>${v.codec}</span></span><span class="trow__tech">${v.size}</span><span class="trow__src">релиз ${v.group} · на серию</span></button></li>`;
  }

  // Jellyfin: что сыграет, видно до запуска — одной строкой; раскрытие даёт выбор.
  // Crunchyroll: язык выбирается на странице тайтла и запоминается для всего сериала.
  function TrackSummary() {
    const a = audioById(state.audio), s = subsById(state.subs), v = versionById(state.version);
    const subsShort = s.id === "off" ? "выключены" : s.id === "signs" ? "надписи" : s.id === "full" ? "полные" : "English";
    return `<button class="tsum${state.tracksOpen ? " is-open" : ""}" data-act="tracks" aria-expanded="${state.tracksOpen}" aria-controls="tset">
      <span class="tsum__item">${icon("microphone")}<span>Озвучка</span><b>${a.studio}</b></span>
      <span class="tsum__item">${icon("subtitles")}<span>Субтитры</span><b>${subsShort}</b></span>
      <span class="tsum__item">${icon("film-strip")}<b>${v.label}</b></span>
      <span class="tsum__caret">${icon("caret-down", { bold: true })}</span>
    </button>`;
  }

  function TrackSettings() {
    if (!state.tracksOpen) return "";
    return `<section class="tset wrap" id="tset" aria-label="Звук, субтитры и версия">
      <div class="tset__grid">
        <div><h3 class="label">Озвучка · ${S.audio.length} ${plural(S.audio.length, ["дорожка", "дорожки", "дорожек"])}</h3><ul class="tlist" role="radiogroup" aria-label="Озвучка">${S.audio.map((a) => AudioRow(a)).join("")}</ul></div>
        <div><h3 class="label">Субтитры</h3><ul class="tlist" role="radiogroup" aria-label="Субтитры">${S.subtitles.map(SubsRow).join("")}</ul></div>
        <div><h3 class="label">Версия видео</h3><ul class="tlist" role="radiogroup" aria-label="Версия видео">${S.versions.map(VersionRow).join("")}</ul></div>
      </div>
      <p class="note">${icon("check-circle", { fill: true })} Выбор запоминается для всего сериала. Если в серии нет выбранной озвучки, сыграет следующая по приоритету — AniLibria, затем оригинал; у таких серий это написано в значке. ASS показываются со шрифтами и стилями релиза.</p>
    </section>`;
  }

  // Люди кружками (Apple TV): актёры с фото, создатели — инициалами
  function People() {
    const cast = S.cast.map((c) => `<li class="person"><span class="person__ph"><img src="${D.img(c.img, 240, 240)}" alt="" width="240" height="240"></span><b>${c.actor}</b><span>${c.character}</span></li>`);
    const staff = S.staff.filter((s) => s.role !== "Студия").map((s) => `<li class="person"><span class="person__ph person__ph--ini">${initials(s.name)}</span><b>${s.name}</b><span>${s.role}</span></li>`);
    return `<ul class="row row--people">${[...cast, ...staff].join("")}</ul>`;
  }

  // «Подробная информация» внизу (Apple TV) — в виде финальных титров афиши
  function Info() {
    const rows = (list) => list.map(([k, v]) => `<div><dt>${k}</dt><dd>${v}</dd></div>`).join("");
    return `<div class="credits">
      <div class="credits__col"><h3 class="label">Об издании</h3><dl>${rows([
        ["Название", T.title], ["Оригинал", T.original], ["Студия", T.studio], ["Режиссёр", S.staff[0].name],
        ["Год", "2023–2025"], ["Страна", T.country], ["Возраст", T.age], ["Жанры", T.genres.join(", ")],
      ])}</dl></div>
      <div class="credits__col"><h3 class="label">Языки и файлы</h3><dl>${rows([
        ["Звук оригинала", "японский · FLAC 2.0"], ["Озвучки", S.audio.filter((a) => a.id !== "ja").map((a) => a.studio).join(", ")],
        ["Субтитры", "русские ASS, английские SRT"], ["Версии", S.versions.map((v) => `<span class="nw">${v.label}</span>`).join(", ")],
        ["Серий", "24 + OVA"], ["На сервере", "33,6 ГБ"],
      ])}</dl></div>
    </div>`;
  }

  function Title() {
    const ep = S.episodes.find((e) => e.current);
    const eps = SEASONS[state.season].episodes;
    const watchedAll = S.franchise.reduce((n, f) => n + f.watched, 0);
    const inList = state.list.has("saito");
    const similar = D.shelves.find((s) => s.id === "because-saito").items.map((id) => D.byId[id]);
    return `<article class="tp">
      <div class="tp__hero" aria-hidden="true"><img src="${T.backdrop}" alt="" width="1920" height="1080"></div>
      ${isPhone() ? `<a class="ph-back" href="#home" aria-label="Назад">${icon("caret-left", { bold: true })}</a>` : ""}
      <div class="wrap tp__head">
        <figure class="tp__poster"><img src="${T.poster}" alt="Постер «${T.title}»" width="600" height="900"></figure>
        <div class="tp__info">
          <p class="kicker kicker--plain">${T.studio} · аниме · ТВ-сериал</p>
          <h1 class="display tp__title">${T.title}</h1>
          <p class="tp__orig">${T.original}<span lang="ja">${T.native}</span></p>
          <p class="tp__meta"><span>${metaLine(T)}</span><span class="tp__rate"><b>${rating(T.rating)}</b> оценка зрителей</span></p>
          <div class="actions tp__actions">
            <a class="btn btn--primary btn--tall" href="#player" data-act="watch">${icon("play", { fill: true })}<span class="btn__two"><b>Продолжить 2×07</b><small>${ep.title} · осталось 22 мин</small></span></a>
            <button class="btn${inList ? " is-on" : ""}" data-act="toggle-list" data-id="saito" aria-pressed="${inList}">${icon(inList ? "check" : "plus", { bold: inList })}<span>${inList ? "В списке" : "В список"}</span></button>
            <button class="btn" data-act="soon" data-msg="Трейлер в макете не собран">${icon("film-slate")}<span>Трейлер</span></button>
          </div>
          ${TrackSummary()}
          <p class="tp__overview">${T.overview}</p>
          <p class="tp__genres">${T.genres.map((g) => `<span>${g}</span>`).join("")}</p>
        </div>
      </div>
      ${TrackSettings()}
      <div class="tp__body">
        <section class="sec wrap">${SecHead("01", "Серии", `${state.season} сезон · ${SEASONS[state.season].year} · ${eps.length} ${plural(eps.length, ["серия", "серии", "серий"])} · просмотрено ${watchedAll} из 26 во франшизе`, Segmented("season", String(state.season), [{ v: "1", label: "1 сезон" }, { v: "2", label: "2 сезон" }], "Сезон"))}
          <ol class="eps">${eps.map((e) => EpisodeRow(e, state.season)).join("")}</ol>
        </section>
        <section class="sec wrap">${SecHead("02", "Порядок просмотра", "Два сезона, OVA и фильм", Segmented("order", state.order, [{ v: "release", label: "Как выходило" }, { v: "chrono", label: "По сюжету" }], "Порядок"))}
          ${Franchise()}
        </section>
        <section class="sec wrap">${SecHead("03", "Похожее", "Тихая мистика и ночные города", RowTools())}<div class="row row--posters">${similar.map(PosterCard).join("")}</div></section>
        <section class="sec wrap">${SecHead("04", "Актёры и создатели", "", RowTools(""))}${People()}</section>
        <section class="sec wrap sec--credits">${SecHead("05", "Подробная информация")}${Info()}</section>
      </div>
    </article>`;
  }

  // ---------- Плеер ----------
  function Timeline(ep) {
    const dur = epDur(ep);
    const ms = markersFor(ep);
    const p = (state.pos / dur) * 100;
    return `<div class="tl" id="tl" role="slider" tabindex="0" aria-label="Перемотка" aria-valuemin="0" aria-valuemax="${dur}" aria-valuenow="${Math.floor(state.pos)}" aria-valuetext="${fmt(state.pos)} из ${fmt(dur)}">
      <div class="tl__track">${ms.map((m) => `<span class="tl__mk tl__mk--${m.type}" style="left:${(m.start / dur) * 100}%;width:${((m.end - m.start) / dur) * 100}%"></span>`).join("")}<span class="tl__fill" data-fill style="width:${p}%"></span></div>
      <span class="tl__knob" data-knob style="left:${p}%"></span>
      <span class="tl__prev" data-hover hidden><span class="tl__frame"><img data-prev-img src="${D.img(ep.img, 480, 270)}" alt="" width="480" height="270"></span><span class="tl__ptime" data-hover-t></span></span>
    </div>`;
  }

  // Монтажный лист: отметки серии по порядку, клик — перемотка
  function Edl(ep) {
    const ms = markersFor(ep);
    return `<div class="edl" aria-label="Монтажный лист">${ms.map((m) => `<button class="edl__item" data-act="jump" data-t="${m.start}" data-start="${m.start}" data-end="${m.end}"><span class="edl__t">${fmt(m.start)}</span>${m.label}</button>`).join("")}</div>`;
  }

  function SubLine() {
    if (state.subs === "off") return "";
    if (state.subs === "signs") return `<div class="ass ass--sign" aria-hidden="true"><span lang="ja">斎藤駅</span><small>станция Сайто · конечная</small></div>`;
    return `<div class="ass ass--line" aria-hidden="true">${LINES[state.subs === "en" ? "en" : "full"]}</div>`;
  }

  // В титрах — «Следующая серия» с отсчётом и «Смотреть титры» (Netflix)
  function NextUp() {
    const nx = nextEp();
    if (!nx) return "";
    return `<div class="nextup" data-nextup hidden>
      <span class="nextup__img"><img src="${D.img(nx.img, 320, 180)}" alt="" width="320" height="180"></span>
      <span class="nextup__text"><span class="label">Следующая серия · <span data-count>${NEXT_COUNT}</span> с</span><b>${nx.n}. ${nx.title}</b></span>
      <span class="nextup__btns">
        <button class="btn btn--glass btn--sm" data-act="credits"><span class="nx-long">Смотреть титры</span><span class="nx-short">Титры</span></button>
        <button class="btn btn--primary btn--sm nextup__go" data-act="next"><span class="nextup__fill" data-countfill></span>${icon("play", { fill: true })}<span>Следующая серия</span></button>
      </span>
    </div>`;
  }

  const playIcon = () => icon(state.playing ? "pause" : "play", { fill: true });
  const volIcon = () => icon(state.muted || state.volume === 0 ? "speaker-x" : state.volume < 0.5 ? "speaker-low" : "speaker-high", { fill: true });

  // Озвучка и субтитры — одна панель в две колонки (Netflix)
  function PanelTracks() {
    const a = audioById(state.audio);
    const off = state.offsets[a.id];
    return `<div class="pp__cols">
      <div><h3 class="label">Озвучка</h3><ul class="tlist" role="radiogroup" aria-label="Озвучка">${S.audio.map((x) => AudioRow(x)).join("")}</ul>
        <div class="sync"><span class="sync__label">Синхронизация · ${a.studio}</span>
          <span class="sync__ctl"><button class="ibtn" data-act="offset" data-v="-10" aria-label="Раньше на 10 мс">${icon("minus", { bold: true })}</button><output>${offsetLabel(off)}</output><button class="ibtn" data-act="offset" data-v="10" aria-label="Позже на 10 мс">${icon("plus", { bold: true })}</button></span>
          <small>Сдвиг хранится для пары «эта озвучка + эта версия видео», файл не меняется</small></div>
      </div>
      <div><h3 class="label">Субтитры</h3><ul class="tlist" role="radiogroup" aria-label="Субтитры">${S.subtitles.map(SubsRow).join("")}</ul></div>
    </div>`;
  }

  function PanelEpisodes() {
    const eps = SEASONS[state.pSeason].episodes;
    return `<ol class="pp__eps">${eps.map((e) => `<li><button class="pe${e.n === state.ep ? " is-on" : ""}" data-act="pick" data-v="${e.n}"${e.n === state.ep ? ' aria-current="true"' : ""}>
      <span class="pe__no">${pad2(e.n)}</span><img src="${D.img(e.img, 320, 180)}" alt="" width="320" height="180"><span class="pe__text"><b>${e.title}</b><small>${e.runtime} мин${e.watched ? " · просмотрено" : ""}${e.n === state.ep ? " · сейчас" : ""}</small><span class="pe__desc">${e.desc}</span></span>
    </button></li>`).join("")}</ol>`;
  }

  function PanelQuality() {
    return `<h3 class="label">Скорость</h3>${Segmented("speed", String(state.speed), SPEEDS.map((v) => ({ v: String(v), label: speedLabel(v) })), "Скорость")}
      <h3 class="label pp__gap">Версия видео</h3><ul class="tlist" role="radiogroup" aria-label="Версия">${S.versions.map(VersionRow).join("")}</ul>
      <p class="note">Видео играет без перекодирования. Если устройство не потянет звук E-AC-3, сервер перекодирует только звук.</p>`;
  }

  function Panel() {
    const titles = { tracks: "Звук и субтитры", episodes: `${state.pSeason} сезон · серии`, quality: "Качество и скорость" };
    const body = state.panel === "tracks" ? PanelTracks() : state.panel === "episodes" ? PanelEpisodes() : PanelQuality();
    return `<aside class="pp pp--${state.panel}" role="dialog" aria-label="${titles[state.panel]}">
      <header class="pp__head"><h2>${titles[state.panel]}</h2><button class="ibtn" data-act="close" aria-label="Закрыть">${icon("x", { bold: true })}</button></header>
      <div class="pp__body">${body}</div>
    </aside>`;
  }

  function PlayerDesk() {
    const ep = curEp();
    const dur = epDur(ep);
    const a = audioById(state.audio);
    const v = versionById(state.version);
    const nx = nextEp();
    return `<div class="pl${state.idle ? " is-idle" : ""}${state.panel ? ` has-panel has-panel--${state.panel}` : ""}" id="pl" data-playing="${state.playing}">
      <div class="pl__stage"><div class="pl__frame"><img class="pl__img" src="${D.img(ep.img, 1920, 1080)}" alt="" width="1920" height="1080" style="animation-delay:-${state.pos}s"></div>${SubLine()}</div>
      <div class="pl__pause" aria-hidden="${state.playing}">
        <p class="label">Вы смотрите</p>
        <p class="display pl__pause-title">${T.title}</p>
        <p class="pl__pause-ep">${state.pSeason} сезон · ${ep.n} серия — ${ep.title}</p>
        <p class="pl__pause-desc">${ep.desc}</p>
      </div>
      <div class="pl__top">
        <a class="ibtn ibtn--lg" href="#title" aria-label="Назад к «${T.title}»">${icon("arrow-left")}</a>
        <div class="pl__title"><b class="display">${T.title}</b><span>${state.pSeason} сезон · ${ep.n} серия — ${ep.title}</span></div>
        <div class="pl__badges"><span class="badge">${v.label} · ${v.codec}</span><span class="badge">${a.studio} · ${a.codec} ${a.channels}</span></div>
      </div>
      <button class="skip" data-skip data-act="skip" hidden></button>
      ${NextUp()}
      <div class="pl__bottom">
        ${Timeline(ep)}
        <div class="pl__ctl">
          <div class="pl__group">
            <button class="ibtn ibtn--play" data-act="play" aria-label="${state.playing ? "Пауза" : "Смотреть"}">${playIcon()}</button>
            <button class="ibtn" data-act="back" aria-label="Назад на 10 секунд">${icon("arrow-counter-clockwise")}</button>
            <button class="ibtn" data-act="fwd" aria-label="Вперёд на 10 секунд">${icon("arrow-clockwise")}</button>
            <span class="vol"><button class="ibtn" data-act="mute" aria-label="${state.muted ? "Включить звук" : "Выключить звук"}" data-vol-icon>${volIcon()}</button><input type="range" min="0" max="1" step="0.05" value="${state.muted ? 0 : state.volume}" aria-label="Громкость" data-vol></span>
            <span class="time"><span data-cur>${fmt(state.pos)}</span> <span class="time__dur">/ ${fmt(dur)}</span></span>
          </div>
          ${Edl(ep)}
          <div class="pl__group pl__group--r">
            <button class="tbtn${state.panel === "tracks" ? " is-on" : ""}" data-act="panel" data-v="tracks" aria-label="Звук и субтитры: ${a.studio}">${icon("subtitles")}<span>${a.studio}</span></button>
            <button class="tbtn${state.panel === "quality" ? " is-on" : ""}" data-act="panel" data-v="quality" aria-label="Качество и скорость">${icon("gauge")}<span>${v.label.split(" ")[0]}${state.speed !== 1 ? ` · ${speedLabel(state.speed)}` : ""}</span></button>
            <button class="tbtn${state.panel === "episodes" ? " is-on" : ""}" data-act="panel" data-v="episodes">${icon("cards")}<span>Серии</span></button>
            ${nx ? `<button class="ibtn" data-act="next" aria-label="Следующая серия: ${esc(nx.title)}">${icon("skip-forward", { fill: true })}</button>` : ""}
            <button class="ibtn" data-act="fullscreen" aria-label="Во весь экран">${icon("corners-out")}</button>
          </div>
        </div>
      </div>
      ${state.panel ? Panel() : ""}
    </div>`;
  }

  function PlayerPhone() {
    const ep = curEp();
    const dur = epDur(ep);
    const later = SEASONS[state.pSeason].episodes.filter((e) => e.n > state.ep).slice(0, 3);
    const chips = (name, list) => `<div class="chips" role="radiogroup">${list.map((o) => `<button class="chip${o.on ? " is-on" : ""}" data-act="${name}" data-v="${o.v}" role="radio" aria-checked="${o.on}">${o.label}</button>`).join("")}</div>`;
    return `<div class="php">
      <div class="php__frame pl" id="pl" data-playing="${state.playing}">
        <div class="pl__frame"><img class="pl__img" src="${D.img(ep.img, 1280, 720)}" alt="" width="1280" height="720" style="animation-delay:-${state.pos}s"></div>
        ${SubLine()}
        <a class="ibtn php__back" href="#title" aria-label="Назад к «${T.title}»">${icon("caret-down", { bold: true })}</a>
        <button class="ibtn php__play" data-act="play" aria-label="${state.playing ? "Пауза" : "Смотреть"}">${playIcon()}</button>
        <button class="skip" data-skip data-act="skip" hidden></button>
        ${NextUp()}
      </div>
      <div class="php__tl">${Timeline(ep)}<div class="php__times"><span data-cur>${fmt(state.pos)}</span><span data-left>−${fmt(dur - state.pos)}</span></div></div>
      <div class="php__ctl">
        <button class="ibtn ibtn--lg" data-act="back" aria-label="Назад на 10 секунд">${icon("arrow-counter-clockwise")}</button>
        <button class="ibtn ibtn--xl" data-act="play" aria-label="${state.playing ? "Пауза" : "Смотреть"}">${playIcon()}</button>
        <button class="ibtn ibtn--lg" data-act="fwd" aria-label="Вперёд на 10 секунд">${icon("arrow-clockwise")}</button>
      </div>
      <div class="php__info wrap">
        <p class="kicker kicker--plain">${T.title} · ${state.pSeason} сезон · ${ep.n} серия</p>
        <h1 class="display php__title">${ep.title}</h1>
        <p class="php__desc">${ep.desc}</p>
        ${Edl(ep)}
      </div>
      <section class="php__sec wrap"><h2 class="label">Озвучка</h2><ul class="tlist" role="radiogroup" aria-label="Озвучка">${S.audio.map((x) => AudioRow(x, true)).join("")}</ul></section>
      <section class="php__sec wrap"><h2 class="label">Субтитры</h2>${chips("subs", S.subtitles.map((s) => ({ v: s.id, on: state.subs === s.id, label: s.lang ? `${s.label}${s.format ? ` · ${s.format}` : ""}` : s.label })))}</section>
      <section class="php__sec wrap"><h2 class="label">Скорость</h2>${chips("speed", SPEEDS.map((v) => ({ v: String(v), on: state.speed === v, label: speedLabel(v) })))}</section>
      <section class="php__sec wrap"><h2 class="label">Версия видео</h2>${chips("version", S.versions.map((v) => ({ v: v.id, on: state.version === v.id, label: v.label })))}</section>
      ${later.length ? `<section class="php__sec wrap"><h2 class="label">Дальше</h2><ol class="pp__eps">${later.map((e) => `<li><button class="pe" data-act="pick" data-v="${e.n}"><span class="pe__no">${pad2(e.n)}</span><img src="${D.img(e.img, 320, 180)}" alt="" width="320" height="180"><span class="pe__text"><b>${e.title}</b><small>${e.runtime} мин${e.recap ? " · с пересказом" : ""}</small></span></button></li>`).join("")}</ol></section>` : `<p class="note wrap">Это последняя серия сезона.</p>`}
    </div>`;
  }

  // ---------- Меню «⋯» и лист долгого нажатия ----------
  let menuEl = null;
  function closeMenu() {
    if (!menuEl) return;
    menuEl.remove();
    menuEl = null;
  }
  function openMenu(kind, id, anchor, point) {
    closeMenu();
    const t = D.byId[id];
    const phone = isPhone();
    let items = [];
    if (kind === "cw") {
      items = [
        { act: "m-open", label: "Подробнее", icon: "info" },
        { act: "m-watched", label: "Отметить просмотренным", icon: "check-circle" },
        { act: "m-remove", label: "Убрать из «Продолжить»", icon: "x-circle" },
      ];
    } else {
      const inList = state.list.has(id), liked = state.liked.has(id);
      items = [
        { act: "m-watch", label: "Смотреть", icon: "play" },
        { act: "m-list", label: inList ? "Убрать из списка" : "В список", icon: inList ? "check" : "plus" },
        { act: "m-like", label: liked ? "Больше не нравится" : "Нравится", icon: "thumbs-up" },
        { act: "m-open", label: "Подробнее", icon: "info" },
      ];
    }
    const head = phone || kind === "pc" ? `<div class="menu__head"><img src="${kind === "cw" ? D.img(D.continueWatching.find((c) => c.id === id).img, 320, 180) : t.poster}" alt="" class="menu__img menu__img--${kind}"><span><b>${t.title}</b><small>${kindLabel(t)} · ${metaLine(t)}</small>${kind === "pc" ? `<small class="menu__text">${t.overview}</small>` : ""}</span></div>` : "";
    menuEl = document.createElement("div");
    menuEl.className = `menu-layer${phone ? " is-sheet" : ""}`;
    menuEl.innerHTML = `<div class="menu-scrim" data-act="m-close"></div><div class="menu" role="menu" aria-label="${esc(t.title)}">${head}${items.map((i) => `<button class="menu__item" role="menuitem" data-act="${i.act}" data-id="${id}">${icon(i.icon)}<span>${i.label}</span></button>`).join("")}${phone ? `<button class="menu__item menu__cancel" data-act="m-close">Отмена</button>` : ""}</div>`;
    document.body.append(menuEl);
    if (!phone) {
      const m = menuEl.querySelector(".menu");
      const r = anchor ? anchor.getBoundingClientRect() : { right: point.x, bottom: point.y, top: point.y };
      const w = m.offsetWidth, h = m.offsetHeight;
      const left = Math.max(12, Math.min(innerWidth - w - 12, r.right - w));
      const top = r.bottom + 6 + h > innerHeight ? Math.max(12, r.top - h - 6) : r.bottom + 6;
      m.style.left = `${left}px`;
      m.style.top = `${top}px`;
    }
    if (!phone) menuEl.querySelector(".menu__item")?.focus({ preventScroll: true });
  }

  // ---------- Рендер ----------
  function render() {
    closeMenu();
    const route = state.route;
    let html;
    if (route === "title") html = Shell(Title(), { route, tab: "anime" });
    else if (route === "player") html = Shell(isPhone() ? PlayerPhone() : PlayerDesk(), { route, mast: false, tabs: false });
    else html = Shell(Home(), { route: "home", tab: "home" });
    const y = window.scrollY;
    document.getElementById("root").innerHTML = html;
    if (route !== "player") window.scrollTo(0, y);
    document.documentElement.dataset.route = route;
    document.title = route === "title" ? `${T.title} — DalyCinema` : route === "player" ? `${curEp().title} · ${T.title} — DalyCinema` : "DalyCinema — Афиша";
    if (route === "player") { lastSec = -1; updatePlayer(); armIdle(); }
    updateArrows();
    onScroll();
  }

  function go(route) {
    state.route = ["home", "title", "player"].includes(route) ? route : "home";
    state.panel = null;
    state.idle = false;
    render();
    window.scrollTo(0, 0);
  }

  // Стрелки рядов: неактивны у края
  function updateArrows() {
    document.querySelectorAll(".sec").forEach((sec) => {
      const row = sec.querySelector(".row");
      const arrs = sec.querySelectorAll(".arr");
      if (!row || !arrs.length) return;
      const max = row.scrollWidth - row.clientWidth;
      arrs[0].disabled = row.scrollLeft <= 2;
      arrs[1].disabled = row.scrollLeft >= max - 2;
      sec.querySelector(".arrows").hidden = max <= 2;
    });
  }

  // ---------- Воспроизведение (имитация: позиция идёт, кадр медленно приближается) ----------
  let last = performance.now();
  function loop(now) {
    const dt = Math.min((now - last) / 1000, 0.5);
    last = now;
    if (state.route === "player" && state.playing) {
      const dur = epDur(curEp());
      state.pos = Math.min(dur, state.pos + dt * state.speed);
      if (state.pos >= dur) { if (!advance()) state.playing = false; }
      updatePlayer();
    }
    requestAnimationFrame(loop);
  }
  requestAnimationFrame(loop);

  function advance() {
    const nx = nextEp();
    if (!nx) return false;
    state.ep = nx.n; state.pos = 0; state.playing = true; state.credits = null;
    render();
    return true;
  }

  let lastSec = -1;
  function updatePlayer() {
    const pl = document.getElementById("pl");
    if (!pl) return;
    const ep = curEp();
    const dur = epDur(ep);
    const p = (state.pos / dur) * 100;
    document.querySelectorAll("[data-fill]").forEach((el) => (el.style.width = `${p}%`));
    document.querySelectorAll("[data-knob]").forEach((el) => (el.style.left = `${p}%`));
    const ms = markersFor(ep);
    // Следующая серия: с начала эндинга, отсчёт идёт, пока не выбрали «Смотреть титры»
    const ending = ms.find((x) => x.type === "ending");
    const nx = nextEp();
    const inCredits = nx && state.pos >= ending.start && state.credits !== epKey();
    const left = Math.max(0, NEXT_COUNT - (state.pos - ending.start));
    document.querySelectorAll("[data-countfill]").forEach((el) => (el.style.width = `${Math.min(100, ((NEXT_COUNT - left) / NEXT_COUNT) * 100)}%`));
    if (inCredits && left <= 0 && state.playing) { advance(); return; }
    const sec = Math.floor(state.pos);
    if (sec !== lastSec) {
      lastSec = sec;
      document.querySelectorAll("[data-cur]").forEach((el) => (el.textContent = fmt(state.pos)));
      document.querySelectorAll("[data-left]").forEach((el) => (el.textContent = `−${fmt(dur - state.pos)}`));
      const tl = document.getElementById("tl");
      if (tl) { tl.setAttribute("aria-valuenow", sec); tl.setAttribute("aria-valuetext", `${fmt(state.pos)} из ${fmt(dur)}`); }
      // Пропуск пересказа и опенинга: сам виден первые секунды отметки, дальше — вместе с управлением
      const m = ms.find((x) => state.pos >= x.start && state.pos < x.end && (x.type === "recap" || x.type === "opening"));
      const showSkip = m && (state.pos - m.start < SKIP_SHOW || !state.idle);
      document.querySelectorAll("[data-skip]").forEach((btn) => {
        btn.hidden = !showSkip;
        if (!showSkip) return;
        const html = `<span>Пропустить ${m.label.toLowerCase()}</span>${icon("skip-forward", { fill: true })}`;
        if (btn.dataset.html !== html) { btn.innerHTML = html; btn.dataset.html = html; btn.setAttribute("aria-label", `Пропустить ${m.label.toLowerCase()} — до ${fmt(m.end)}`); }
        btn.dataset.target = String(m.end);
      });
      document.querySelectorAll("[data-nextup]").forEach((el) => (el.hidden = !inCredits));
      document.querySelectorAll("[data-count]").forEach((el) => (el.textContent = Math.ceil(left)));
      document.querySelectorAll(".edl__item").forEach((b) => b.classList.toggle("is-now", state.pos >= +b.dataset.start && state.pos < +b.dataset.end));
    }
    pl.dataset.playing = String(state.playing);
  }

  function setPlaying(v) {
    state.playing = v;
    document.querySelectorAll('[data-act="play"]').forEach((b) => { b.innerHTML = playIcon(); b.setAttribute("aria-label", v ? "Пауза" : "Смотреть"); });
    const pl = document.getElementById("pl");
    if (pl) pl.dataset.playing = String(v);
    document.querySelector(".pl__pause")?.setAttribute("aria-hidden", String(v));
    wake();
  }

  function seek(to) {
    const dur = epDur(curEp());
    state.pos = Math.max(0, Math.min(dur - 0.5, to));
    lastSec = -1;
    document.querySelectorAll(".pl__img").forEach((img) => (img.style.animationDelay = `-${state.pos}s`));
    updatePlayer();
    wake();
  }

  // Управление и курсор прячутся через 3 с, если ничего не происходит
  let idleTimer = 0;
  function armIdle() {
    clearTimeout(idleTimer);
    idleTimer = setTimeout(() => {
      if (state.route === "player" && state.playing && !state.panel && !isPhone() && !dragging) {
        state.idle = true;
        document.getElementById("pl")?.classList.add("is-idle");
        lastSec = -1; updatePlayer();
      }
    }, 3000);
  }
  function wake() {
    if (state.idle) { state.idle = false; document.getElementById("pl")?.classList.remove("is-idle"); lastSec = -1; updatePlayer(); }
    armIdle();
  }

  // ---------- Уведомления ----------
  function toast(msg) {
    const box = document.getElementById("toasts");
    const el = document.createElement("div");
    el.className = "toast";
    el.textContent = msg;
    box.replaceChildren(el);
    clearTimeout(toast.t);
    toast.t = setTimeout(() => el.classList.add("is-out"), 2600);
    setTimeout(() => el.remove(), 3000);
  }

  function toggleList(id) {
    const t = D.byId[id];
    if (state.list.has(id)) { state.list.delete(id); toast(`«${t.title}» убрано из списка`); }
    else { state.list.add(id); toast(`«${t.title}» в вашем списке`); }
    render();
  }
  function toggleLike(id) {
    const t = D.byId[id];
    if (state.liked.has(id)) state.liked.delete(id); else { state.liked.add(id); toast(`Будем советовать похожее на «${t.title}»`); }
    render();
  }
  function openTitle(id) {
    if (id === "saito") location.hash = "title";
    else toast(`Страница в макете собрана только для «${T.title}»`);
  }

  // ---------- События ----------
  let suppressClick = false;
  document.addEventListener("click", (e) => {
    if (suppressClick) { suppressClick = false; e.preventDefault(); e.stopPropagation(); return; }
    const el = e.target.closest("[data-act]");
    if (!el) return;
    const act = el.dataset.act;
    const v = el.dataset.v;
    const id = el.dataset.id;
    switch (act) {
      case "soon": e.preventDefault(); toast(el.dataset.msg || "Этот раздел в макете не собран"); break;
      case "watch": e.preventDefault(); state.pSeason = 2; state.ep = 7; state.pos = S.position; state.playing = true; state.credits = null; if (location.hash === "#player") go("player"); else location.hash = "player"; break;
      case "season": state.season = +v; render(); break;
      case "order": state.order = v; render(); break;
      case "tracks": state.tracksOpen = !state.tracksOpen; render(); break;
      case "audio": state.audio = v; render(); toast(`Озвучка: ${audioById(v).studio} — для всех серий`); break;
      case "subs": state.subs = v; render(); break;
      case "version": state.version = v; render(); break;
      case "speed": state.speed = +v; render(); break;
      case "toggle-list": toggleList(id); break;
      case "toggle-like": toggleLike(id); break;
      case "scroll": {
        const row = el.closest(".sec").querySelector(".row");
        row.scrollBy({ left: +el.dataset.dir * row.clientWidth * 0.9, behavior: reduced.matches ? "auto" : "smooth" });
        break;
      }
      case "menu": e.preventDefault(); if (menuEl) closeMenu(); else openMenu(el.dataset.kind, id, el); break;
      case "m-close": closeMenu(); break;
      case "m-open": closeMenu(); openTitle(id); break;
      case "m-watch": closeMenu(); if (id === "saito") { state.pSeason = 2; state.ep = 7; state.pos = S.position; location.hash = "player"; } else toast("Плеер в макете собран для «Станции Сайто»"); break;
      case "m-list": closeMenu(); toggleList(id); break;
      case "m-like": closeMenu(); toggleLike(id); break;
      case "m-watched": closeMenu(); state.hiddenCW.add(id); render(); toast(`«${D.byId[id].title}» отмечено просмотренным`); break;
      case "m-remove": closeMenu(); state.hiddenCW.add(id); render(); toast(`«${D.byId[id].title}» убрано из «Продолжить»`); break;
      case "ep": {
        state.pSeason = +el.dataset.s; state.ep = +v;
        const ep = curEp();
        state.pos = ep.current ? S.position : 0; state.playing = true; state.credits = null;
        location.hash = "player"; break;
      }
      case "pick": state.ep = +v; state.pos = 0; state.playing = true; state.panel = null; state.credits = null; render(); window.scrollTo(0, 0); break;
      case "next": advance(); break;
      case "credits": state.credits = epKey(); lastSec = -1; updatePlayer(); break;
      case "play": setPlaying(!state.playing); break;
      case "back": seek(state.pos - 10); break;
      case "fwd": seek(state.pos + 10); break;
      case "jump": seek(+el.dataset.t); break;
      case "skip": seek(+el.dataset.target); break;
      case "mute": state.muted = !state.muted; el.innerHTML = volIcon(); document.querySelector("[data-vol]").value = state.muted ? 0 : state.volume; break;
      case "panel": state.panel = state.panel === v ? null : v; state.idle = false; render(); break;
      case "close": state.panel = null; render(); break;
      case "offset": state.offsets[state.audio] += +v; render(); break;
      case "fullscreen": {
        const pl = document.getElementById("pl");
        if (document.fullscreenElement) document.exitFullscreen?.(); else pl?.requestFullscreen?.().catch(() => toast("Полный экран недоступен в этом окне"));
        break;
      }
    }
  });

  // Правый клик по карточке — то же меню (на компьютере)
  document.addEventListener("contextmenu", (e) => {
    const card = e.target.closest("[data-card]");
    if (!card || isPhone()) return;
    e.preventDefault();
    openMenu(card.dataset.card === "cw" ? "cw" : "pc", card.dataset.id, null, { x: e.clientX, y: e.clientY });
  });

  document.addEventListener("input", (e) => {
    if (e.target.matches("[data-vol]")) {
      state.volume = +e.target.value;
      state.muted = state.volume === 0;
      const b = document.querySelector("[data-vol-icon]");
      if (b) b.innerHTML = volIcon();
    }
  });

  // Долгое нажатие на карточку на телефоне — лист с действиями
  let pressTimer = 0, pressStart = null;
  document.addEventListener("pointerdown", (e) => {
    const card = e.target.closest("[data-card]");
    if (card && isPhone() && e.pointerType !== "mouse") {
      pressStart = { x: e.clientX, y: e.clientY };
      pressTimer = setTimeout(() => {
        suppressClick = true;
        setTimeout(() => (suppressClick = false), 600);
        openMenu(card.dataset.card === "cw" ? "cw" : "pc", card.dataset.id);
        navigator.vibrate?.(10);
      }, 500);
    }
  });
  const cancelPress = (e) => {
    if (!pressStart) return;
    if (e.type === "pointermove" && Math.hypot(e.clientX - pressStart.x, e.clientY - pressStart.y) < 10) return;
    clearTimeout(pressTimer); pressStart = null;
  };
  document.addEventListener("pointermove", cancelPress);
  document.addEventListener("pointerup", cancelPress);
  document.addEventListener("pointercancel", cancelPress);

  // Таймлайн: клик, перетаскивание и превью кадра над ним
  let dragging = false;
  const tlFrac = (tl, x) => { const r = tl.getBoundingClientRect(); return Math.max(0, Math.min(1, (x - r.left) / r.width)); };
  function showPreview(tl, f) {
    const hov = tl.querySelector("[data-hover]");
    if (!hov) return;
    const t = f * epDur(curEp());
    const m = markersFor(curEp()).find((x) => t >= x.start && t < x.end);
    const w = tl.getBoundingClientRect().width;
    const half = hov.offsetWidth / 2 || 90;
    hov.hidden = false;
    hov.style.left = `${Math.max(half, Math.min(w - half, f * w))}px`;
    hov.querySelector("[data-hover-t]").textContent = `${fmt(t)}${m ? ` · ${m.label}` : ""}`;
    // Кадр-заглушка: тот же кадр с другим кадрированием по времени
    const img = hov.querySelector("[data-prev-img]");
    if (img) img.style.objectPosition = `${Math.round(f * 100)}% ${Math.round(30 + f * 40)}%`;
  }
  document.addEventListener("pointerdown", (e) => {
    const tl = e.target.closest(".tl");
    if (!tl) return;
    dragging = true;
    tl.setPointerCapture?.(e.pointerId);
    const f = tlFrac(tl, e.clientX);
    seek(f * epDur(curEp()));
    showPreview(tl, f);
  });
  document.addEventListener("pointermove", (e) => {
    if (state.route === "player") wake();
    const tl = e.target.closest?.(".tl") || (dragging && document.getElementById("tl"));
    if (!tl) return;
    const f = tlFrac(tl, e.clientX);
    if (dragging) seek(f * epDur(curEp()));
    showPreview(tl, f);
  });
  document.addEventListener("pointerup", () => {
    if (dragging && isPhone()) document.querySelectorAll("[data-hover]").forEach((h) => (h.hidden = true));
    dragging = false;
  });
  document.addEventListener("pointerout", (e) => { const tl = e.target.closest?.(".tl"); if (tl && !dragging && !tl.contains(e.relatedTarget)) { const h = tl.querySelector("[data-hover]"); if (h) h.hidden = true; } });

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      if (menuEl) { closeMenu(); return; }
      if (state.panel) { state.panel = null; render(); }
      else if (state.tracksOpen) { state.tracksOpen = false; render(); }
      document.getElementById("toasts").replaceChildren();
      return;
    }
    if (state.route !== "player") return;
    if (e.target.matches?.("input, textarea")) return;
    if (e.key === " " || e.key === "k") { e.preventDefault(); setPlaying(!state.playing); }
    else if (e.key === "ArrowLeft") { e.preventDefault(); seek(state.pos - 10); }
    else if (e.key === "ArrowRight") { e.preventDefault(); seek(state.pos + 10); }
    else if (e.key === "f") document.querySelector('[data-act="fullscreen"]')?.click();
    else if (e.key === "s") { const b = document.querySelector("[data-skip]:not([hidden])"); if (b) b.click(); }
    else if (e.key === "n") advance();
    else wake();
  });

  // Строка состояния iOS получает подложку при прокрутке; стрелки рядов — по прокрутке ряда
  function onScroll() {
    document.documentElement.classList.toggle("is-scrolled", window.scrollY > 8);
  }
  window.addEventListener("scroll", onScroll, { passive: true });
  document.addEventListener("scroll", (e) => { if (e.target.classList?.contains("row")) updateArrows(); }, { capture: true, passive: true });
  window.addEventListener("resize", updateArrows);

  window.addEventListener("hashchange", () => go(location.hash.slice(1)));
  phoneMQ.addEventListener("change", render);
  reduced.addEventListener?.("change", render);
  state.route = ["home", "title", "player"].includes(location.hash.slice(1)) ? location.hash.slice(1) : "home";
  render();
})();

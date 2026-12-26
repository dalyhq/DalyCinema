// DalyCinema — направление А «Темнота». Живой прототип: главная, страница тайтла, плеер.
// Характер — тёмный зал и почти невидимый хром; устройство экранов — проверенные паттерны
// Netflix, Apple TV, Prime Video, Crunchyroll и Jellyfin (см. README, «Опора на платформы»).
// Компоненты — функции, которые возвращают разметку; экраны собираются из них.
(() => {
  "use strict";

  const D = window.DC;
  const S = D.saito;
  const SAITO = D.byId.saito;

  // ---------- Утилиты ----------

  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const esc = (v) => String(v ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
  const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
  const icon = (name, o = {}) => `<i class="${o.fill ? "ph-fill" : "ph"} ph-${name}${o.cls ? " " + o.cls : ""}" aria-hidden="true"></i>`;
  const isPhone = () => matchMedia("(max-width: 699px)").matches;
  const reduced = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
  const NB = " ";
  const dot = ` <span class="sep" aria-hidden="true">·</span> `;
  const join = (parts) => parts.filter(Boolean).join(dot);

  function plural(n, forms) {
    const a = Math.abs(n) % 100, b = a % 10;
    if (a > 10 && a < 20) return forms[2];
    if (b > 1 && b < 5) return forms[1];
    if (b === 1) return forms[0];
    return forms[2];
  }
  const time = (sec) => {
    const s = Math.max(0, Math.round(sec));
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
    return h ? `${h}:${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}` : `${m}:${String(r).padStart(2, "0")}`;
  };
  const runtime = (min) => (min >= 60 ? `${Math.floor(min / 60)}${NB}ч${min % 60 ? ` ${min % 60}${NB}мин` : ""}` : `${min}${NB}мин`);
  const rating = (r) => `${icon("star", { fill: true, cls: "star" })}${String(r).replace(".", ",")}`;
  const KIND = { film: "Фильм", series: "Сериал", anime: "Аниме" };

  function subtitleOf(t) {
    if (t.kind === "film") return join([t.year, runtime(t.runtime)]);
    if (t.kind === "anime" && t.format === "Фильм") return join([t.year, "Аниме-фильм"]);
    return join([t.year, `${t.seasons}${NB}${plural(t.seasons, ["сезон", "сезона", "сезонов"])}`]);
  }

  // Знак «Проектор»: экран, луч-«плей», объектив — тот же, что design/brand/glyph.svg
  const GLYPH = `<svg class="glyph" viewBox="0 0 100 100" aria-hidden="true"><g fill="currentColor" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="M19 25V75" fill="none" stroke-width="10.5"/><path d="M35 31V69L66 50Z" stroke-width="8"/><circle cx="82" cy="50" r="7.5" stroke="none"/></g></svg>`;

  const IOS = `<div class="ios-status" aria-hidden="true"><span>21:40</span><span class="ios-status__icons">
      <svg width="18" height="12" viewBox="0 0 18 12" fill="#fff"><rect x="0" y="7.5" width="3" height="4.5" rx="1"/><rect x="5" y="5" width="3" height="7" rx="1"/><rect x="10" y="2.5" width="3" height="9.5" rx="1"/><rect x="15" y="0" width="3" height="12" rx="1"/></svg>
      <svg width="16" height="12" viewBox="0 0 16 12" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><path d="M1.6 4.4a9.4 9.4 0 0 1 12.8 0"/><path d="M4.2 7.1a5.6 5.6 0 0 1 7.6 0"/><circle cx="8" cy="10" r="1.4" fill="#fff" stroke="none"/></svg>
      <svg width="27" height="13" viewBox="0 0 27 13"><rect x=".5" y=".5" width="23" height="12" rx="3.6" fill="none" stroke="#fff" stroke-opacity=".4"/><rect x="2" y="2" width="15" height="9" rx="2.2" fill="#fff"/><path d="M25 4.4v4.2c.8-.3 1.4-1.1 1.4-2.1s-.6-1.8-1.4-2.1z" fill="#fff" fill-opacity=".45"/></svg>
    </span></div>`;

  // ---------- Данные поверх общих (общие фикстуры не трогаем) ----------

  // Первый сезон «Станции Сайто»: в общих данных только второй
  const SEASON1 = ["Пассажир без лица", "Ночной перрон", "Билет до Сайто", "Смотритель", "Шесть минут до полуночи", "Забытый вагон",
    "Мио помнит", "Радиорубка", "Снег на рельсах", "Пустое расписание", "Тот, кто вернулся", "Последний поезд"]
    .map((title, i) => ({ n: i + 1, title, runtime: 24, img: [242, 220, 232, 1033, 1078, 117, 1005, 1064, 1036, 227, 249, 1022][i], watched: true }));
  // Описания серий — одна-две строки, как в списке серий Netflix и Apple TV
  const DESC = {
    1: ["Мио замечает, что утром в поезде на одного пассажира меньше, чем было вечером.", "На ночном перроне Мио встречает смотрителя, который не отбрасывает тени.",
      "Билет до станции Сайто нельзя купить — его можно только найти.", "Смотритель просит Мио не приходить на станцию после полуночи.",
      "Последние минуты перед отправлением тянутся дольше, чем должны.", "В депо стоит вагон, которого нет ни в одном списке.",
      "Мио понимает, что помнит всех уехавших — и только она.", "Из радиорубки доносятся объявления, которые никто не делал.",
      "Снег засыпает пути, но поезд всё равно приходит вовремя.", "На табло нет ни одного рейса, а пассажиры всё равно ждут.",
      "Один из уехавших возвращается и ничего не помнит.", "Мио садится в последний поезд, чтобы узнать, куда он едет."],
    2: ["После финала первого сезона Мио возвращается на станцию и находит мальчика, которого никто не ищет.",
      "На табло появляется рейс без номера и времени. Тацуя уверен, что это чья-то шутка.",
      "Снег засыпает пути, и последний поезд впервые не приходит. Пассажиры остаются до утра.",
      "Смотритель включает старое радио и слышит объявления, записанные двадцать лет назад.",
      "В кассе находят корешок билета на имя Мио — купленный за год до её рождения.",
      "Каждую ночь станция на семь минут замолкает. Рин засекает время и решает остаться внутри.",
      "Мио идёт по путям в туннель, куда уезжает поезд, и впервые видит, где он останавливается.",
      "В начале — пересказ первой половины сезона. Потом Тацуя находит станцию, которой нет на картах.",
      "Смотритель рассказывает Мио, почему он помнит пассажиров так же, как она.",
      "Поезд впервые возвращается. В вагоне — все, кто уехал за последний год.",
      "Город вспоминает тех, кого забыл, и не все этому рады.",
      "Финал сезона. Без опенинга: серия начинается сразу с отправления."],
  };
  // Озвучка Jaskier выходит позже субтитров — значки у серий, как «Dub | Sub» у Crunchyroll
  const hasDub = (season, n) => !(season === 2 && n >= 11);
  // Строки субтитров для демонстрации стилей ASS
  const LINES = {
    song: { signs: "Yoru no eki de, kimi wo matteru", full: "На ночной станции я жду тебя", en: "At the night station, I wait for you" },
    talk: { signs: null, full: "— Ты тоже его помнишь? Того, кто уехал вчера.", en: "— You remember him too? The one who left yesterday." },
  };
  const SIGN = "斎藤駅 · Станция Сайто";
  const SPEEDS = [0.75, 1, 1.25, 1.5, 2];

  // ---------- Состояние ----------

  const state = {
    route: "home",
    season: S.season,
    order: "release",
    audio: (S.audio.find((a) => a.preferred) || S.audio[0]).id,
    subs: "signs",
    version: S.versions.find((v) => v.selected).id,
    episode: 7,
    pos: S.position,
    playing: true,
    speed: 1,
    sheet: null, // "audio" | "episodes" | null
    skips: 2, // сколько серий подряд опенинг пропускали вручную
    autoSkip: false,
    creditsDismissed: false,
    list: new Set(["saito", "kodama-forest"]),
    liked: new Set(),
    hiddenCW: new Set(),
    prefsOpen: false,
    phoneTab: "audio",
  };

  const seasonEpisodes = (n) => (n === 1 ? SEASON1 : S.episodes);
  const ep = () => S.episodes.find((e) => e.n === state.episode);
  const nextEp = () => S.episodes.find((e) => e.n === state.episode + 1);
  const duration = () => (state.episode === 7 ? S.episodeDuration : ep().runtime * 60 + 10);
  function markers() {
    if (state.episode === 7) return S.markers;
    const e = ep(), dur = duration(), out = [];
    let t = 0;
    if (e.recap) { out.push({ type: "recap", label: "Пересказ", start: 0, end: 64, confidence: "высокая" }); t = 70; }
    if (!e.noOpening) out.push({ type: "opening", label: "Опенинг", start: t, end: t + 90, confidence: "высокая" });
    out.push({ type: "ending", label: "Эндинг", start: dur - 140, end: dur - 50, confidence: "высокая" });
    out.push({ type: "preview", label: "Анонс", start: dur - 50, end: dur, confidence: "высокая" });
    return out;
  }
  const markerAt = (t) => markers().find((m) => t >= m.start && t < m.end);
  const audioOf = (id = state.audio) => S.audio.find((a) => a.id === id);
  const subsOf = (id = state.subs) => S.subtitles.find((s) => s.id === id);
  const versionOf = (id = state.version) => S.versions.find((v) => v.id === id);
  const audioName = (a) => (a.studio === "Оригинал" ? `${a.lang} · оригинал` : `${a.lang} · ${a.studio}`);
  const audioShort = (a) => (a.studio === "Оригинал" ? "японский оригинал" : a.studio);
  const subsShort = (s) => (s.id === "off" ? "выключены" : s.id === "en" ? "English" : s.label.toLowerCase());
  const leftMin = () => Math.max(1, Math.round((duration() - state.pos) / 60));

  // ---------- Общие компоненты ----------

  const Logo = () => `<a class="logo" href="#home" aria-label="DalyCinema — на главную">${GLYPH}<span>DalyCinema</span></a>`;
  const Avatar = () => `<button class="avatar" type="button" aria-label="Профиль: ${esc(D.user.name)}" data-action="toast" data-msg="Профили — в следующих макетах"><span>${esc(D.user.initial)}</span></button>`;

  // Верхняя навигация, как у Netflix и Prime Video: разделы слева, поиск и профиль справа, всегда на месте
  function TopNav() {
    const items = D.nav.filter((n) => n.id !== "search");
    const active = state.route === "title" ? "anime" : "home";
    return `<header class="topnav" id="topnav">
      ${Logo()}
      <nav class="topnav__links" aria-label="Разделы">${items.map((n) => `<a href="${n.id === "anime" ? "#title" : "#home"}" class="${n.id === active ? "is-active" : ""}"${n.id === active ? ' aria-current="page"' : ""}>${esc(n.label)}</a>`).join("")}</nav>
      <div class="topnav__end">
        <button class="search-btn" type="button" data-action="toast" data-msg="Поиск — в следующих макетах" aria-keyshortcuts="/">${icon("magnifying-glass")}<span>Поиск</span><kbd>/</kbd></button>
        ${Avatar()}
      </div>
    </header>`;
  }

  function TabBar() {
    const tabs = [["home", "Главная", "house"], ["search", "Поиск", "magnifying-glass"], ["anime", "Аниме", "sparkle"], ["library", "Медиатека", "books"], ["downloads", "Загрузки", "download-simple"]];
    const active = state.route === "title" ? "anime" : "home";
    return `<nav class="tabbar" aria-label="Разделы"><div class="tabbar__row">${tabs.map(([id, label, ic]) =>
      `<a class="tabbar__item${id === active ? " is-active" : ""}" href="${id === "anime" ? "#title" : "#home"}"${id === "search" ? ' data-action="toast" data-msg="Поиск — в следующих макетах"' : ""}${id === active ? ' aria-current="page"' : ""}>${icon(ic, { fill: id === active })}<span>${label}</span></a>`).join("")}</div></nav>`;
  }

  // Кнопка главного действия — единственное янтарное на экране
  const PlayBtn = (label, o = {}) => `<a class="btn btn--play" href="${o.href || "#player"}">${icon("play", { fill: true })}<span>${esc(label)}</span>${o.note ? `<span class="btn__note">${esc(o.note)}</span>` : ""}</a>`;
  // Второстепенные действия: видимые, но тихие — на телефоне превращаются в «иконку над подписью»
  const GhostBtn = (label, ic, o = {}) => {
    const attrs = `${o.action ? ` data-action="${o.action}"` : ""}${o.id ? ` data-id="${o.id}"` : ""}${o.msg ? ` data-msg="${esc(o.msg)}"` : ""}${o.pressed != null ? ` aria-pressed="${o.pressed}"` : ""}`;
    const inner = `${icon(ic, { fill: o.on })}<span>${esc(label)}</span>`;
    return o.href ? `<a class="btn btn--ghost${o.on ? " is-on" : ""}" href="${o.href}"${attrs}>${inner}</a>` : `<button class="btn btn--ghost${o.on ? " is-on" : ""}" type="button"${attrs}>${inner}</button>`;
  };
  const Progress = (p, o = {}) => `<span class="progress${o.cls ? " " + o.cls : ""}" role="progressbar" aria-label="Просмотрено" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${Math.round(p * 100)}"><i style="width:${(p * 100).toFixed(1)}%"></i></span>`;
  const Arrows = () => `<div class="shelf__nav"><button class="icon-btn icon-btn--sm" type="button" data-scroll="-1" aria-label="Прокрутить назад">${icon("caret-left")}</button><button class="icon-btn icon-btn--sm" type="button" data-scroll="1" aria-label="Прокрутить вперёд">${icon("caret-right")}</button></div>`;

  // Заголовок полки: название, причина, «Все» и стрелки (стрелки — только на компьютере)
  function ShelfHead(title, reason, o = {}) {
    return `<div class="shelf__head">
      <div class="shelf__titles"><h2 class="shelf__title">${esc(title)}</h2>${reason ? `<p class="shelf__reason">${esc(reason)}</p>` : ""}</div>
      ${o.all === false ? "" : `<a class="shelf__all" href="#home" data-action="toast" data-msg="«${esc(title)}» целиком — в следующих макетах">Все${icon("caret-right")}</a>`}
      ${Arrows()}
    </div>`;
  }

  // Быстрые действия при наведении (компьютер): смотреть, в список, нравится и пара строк меты.
  // На телефоне те же действия — по долгому нажатию.
  function Quick(t) {
    const inList = state.list.has(t.id), liked = state.liked.has(t.id);
    return `<div class="card__quick">
      <div class="card__btns">
        <a class="qbtn qbtn--play" href="${t.id === "saito" ? "#player" : "#title"}" aria-label="Смотреть «${esc(t.title)}»">${icon("play", { fill: true })}</a>
        <button class="qbtn${inList ? " is-on" : ""}" type="button" data-act="list" data-id="${t.id}" aria-pressed="${inList}" aria-label="${inList ? "Убрать из списка" : "В список"}">${icon(inList ? "check" : "plus")}</button>
        <button class="qbtn${liked ? " is-on" : ""}" type="button" data-act="like" data-id="${t.id}" aria-pressed="${liked}" aria-label="Нравится">${icon("thumbs-up", { fill: liked })}</button>
      </div>
      <p class="card__meta">${join([t.age, rating(t.rating)])}</p>
      <p class="card__meta card__meta--genres">${esc(t.genres.slice(0, 2).join(", "))}</p>
    </div>`;
  }

  function Still(t) {
    return `<div class="card card--still" data-card="${t.id}">
      <a class="card__link" href="#title"><span class="card__media"><img src="${t.still}" alt="" loading="lazy" decoding="async"></span>
        <span class="card__title">${esc(t.title)}</span><span class="card__sub">${subtitleOf(t)}</span></a>
      ${Quick(t)}
    </div>`;
  }
  function Poster(t) {
    return `<div class="card card--poster" data-card="${t.id}">
      <a class="card__link" href="#title"><span class="card__media"><img src="${t.poster}" alt="" loading="lazy" decoding="async"></span>
        <span class="card__title">${esc(t.title)}</span><span class="card__sub">${join([KIND[t.kind], t.year])}</span></a>
      ${Quick(t)}
    </div>`;
  }

  // «Продолжить просмотр»: кадр 16:9, полоса прогресса, серия и сколько осталось, меню «⋯» всегда видно
  function ContinueCard(c) {
    const t = D.byId[c.id];
    const href = c.id === "saito" ? "#player" : "#title";
    return `<div class="card card--still card--continue" data-card="${c.id}" data-cw="1">
      <a class="card__link" href="${href}" aria-label="Продолжить «${esc(t.title)}», ${esc(c.label === "Фильм" ? "фильм" : c.label)}, ${esc(c.left)}">
        <span class="card__media"><img src="${D.img(c.img, 640, 360)}" alt="" loading="lazy" decoding="async"><span class="card__play">${icon("play", { fill: true })}</span>${Progress(c.progress, { cls: "progress--card" })}</span>
        <span class="card__title">${esc(t.title)}</span>
        <span class="card__sub">${c.label === "Фильм" ? "" : `${esc(c.label)}${dot}`}${esc(c.left)}</span>
      </a>
      <button class="more-btn" type="button" data-menu="cw" data-id="${c.id}" aria-label="Ещё: «${esc(t.title)}»" aria-haspopup="menu">${icon("dots-three", { cls: "more-btn__i" })}</button>
    </div>`;
  }

  // ---------- Главная ----------

  // Герой-баннер (Netflix, Apple TV): название, одна строка причины, «Смотреть» + «Подробнее»
  function Spotlight() {
    const t = D.byId[D.spotlight.id];
    const cw = D.continueWatching.find((c) => c.id === t.id);
    const inList = state.list.has(t.id);
    return `<section class="spot" aria-label="Главное сегодня">
      <img class="spot__img" src="${t.backdrop}" alt="" fetchpriority="high">
      <div class="spot__scrim" aria-hidden="true"></div>
      <div class="spot__body">
        <p class="eyebrow">${join([KIND[t.kind], `${t.seasons}${NB}сезона`, t.year, t.genres.join(", "), t.age, rating(t.rating)])}</p>
        <h1 class="display">${esc(t.title)}</h1>
        <p class="spot__reason">${esc(D.spotlight.reason)}</p>
        <div class="actions">
          ${PlayBtn(cw ? "Продолжить 1×04" : "Смотреть", { href: "#title" })}
          ${GhostBtn("Подробнее", "info", { href: "#title" })}
          <button class="round-btn${inList ? " is-on" : ""}" type="button" data-act="list" data-id="${t.id}" aria-pressed="${inList}" aria-label="${inList ? "Убрать из списка" : "Добавить в список"}">${icon(inList ? "check" : "plus")}</button>
        </div>
        ${cw ? `<div class="spot__resume">${Progress(cw.progress)}<span>${esc(cw.label)}${dot}${esc(cw.left)}</span></div>` : ""}
      </div>
    </section>`;
  }

  function HomePage() {
    const cw = D.continueWatching.filter((c) => !state.hiddenCW.has(c.id));
    const shelves = D.shelves.map((s, i) => `<section class="shelf" aria-label="${esc(s.title)}">
        ${ShelfHead(s.title, s.reason)}
        <div class="row scroll-x ${i === 0 ? "row--still" : "row--poster"}" data-row>${s.items.map((id) => (i === 0 ? Still(D.byId[id]) : Poster(D.byId[id]))).join("")}</div>
      </section>`).join("");
    return `<div class="page page--home">
      <header class="phone-head">${Logo()}<span class="phone-head__end"><button class="icon-btn" type="button" aria-label="Поиск" data-action="toast" data-msg="Поиск — в следующих макетах">${icon("magnifying-glass")}</button>${Avatar()}</span></header>
      ${Spotlight()}
      <div class="below">
        ${cw.length ? `<section class="shelf shelf--continue" aria-label="Продолжить просмотр">
          ${ShelfHead("Продолжить просмотр", `${D.user.name} · ${cw.length} ${plural(cw.length, ["тайтл", "тайтла", "тайтлов"])}`, { all: false })}
          <div class="row row--still scroll-x" data-row>${cw.map(ContinueCard).join("")}</div>
        </section>` : ""}
        ${shelves}
        <footer class="foot">${GLYPH}<span>DalyCinema · ваш сервер · 1 248 фильмов, 214 сериалов, 96 аниме</span></footer>
      </div>
    </div>`;
  }

  // ---------- Страница тайтла ----------

  // Серия списком (Netflix, Apple TV): кадр, номер, название, длительность, описание, прогресс, значки озвучки
  function EpisodeRow(e, season, o = {}) {
    const isCur = season === S.season && e.n === state.episode;
    const watched = isCur ? false : o.watchedBefore != null ? e.n < o.watchedBefore || e.watched : e.watched;
    const dub = hasDub(season, e.n);
    const status = isCur ? `смотрите${NB}· осталось ${leftMin()}${NB}мин` : watched ? "просмотрено" : e.recap ? "пересказ в начале" : e.noOpening ? "без опенинга" : "";
    return `<button class="eprow${watched ? " is-watched" : ""}${isCur ? " is-current" : ""}" type="button" data-ep="${e.n}" data-season="${season}" aria-label="${season} сезон, ${e.n} серия: ${esc(e.title)}${watched ? ", просмотрено" : ""}${isCur ? ", продолжить" : ""}">
      <span class="eprow__media"><img src="${D.img(e.img, 480, 270)}" alt="" loading="lazy" decoding="async">
        ${watched ? `<span class="eprow__done">${icon("check-circle", { fill: true })}</span>` : ""}
        <span class="eprow__play">${icon("play", { fill: true })}</span>
        ${isCur ? Progress(state.pos / duration(), { cls: "progress--card" }) : ""}
      </span>
      <span class="eprow__body">
        <span class="eprow__line"><span class="eprow__n">${e.n}</span><span class="eprow__title">${esc(e.title)}</span><span class="eprow__dur">${e.runtime}${NB}мин</span></span>
        ${o.compact ? "" : `<span class="eprow__desc">${esc(DESC[season][e.n - 1])}</span>`}
        <span class="eprow__tags"><span class="badge${dub ? "" : " is-off"}">${dub ? "Озвучка" : "Озвучка позже"}</span><span class="badge">Субтитры</span>${status ? `<span class="eprow__status">${status}</span>` : ""}</span>
      </span>
    </button>`;
  }

  function FranchiseCard(f, i) {
    const status = f.upcoming ? "выйдет в 2026" : f.watched >= f.episodes ? "просмотрено" : f.watched ? `смотрите: ${f.watched} из ${f.episodes}` : "не начато";
    return `<div class="fr${f.id === "s2" ? " is-current" : ""}">
      <span class="fr__media"><img src="${D.img(f.img, 480, 270)}" alt="" loading="lazy" decoding="async"><span class="fr__num">${i + 1}</span></span>
      <span class="fr__title">${esc(f.label)}</span>
      <span class="fr__meta">${join([f.format, f.year, f.episodes > 1 ? `${f.episodes}${NB}${plural(f.episodes, ["серия", "серии", "серий"])}` : null])}</span>
      <span class="fr__status${f.upcoming ? " is-upcoming" : ""}">${status}</span>
    </div>`;
  }

  function AudioOpt(a) {
    const on = a.id === state.audio;
    return `<button class="opt${on ? " is-selected" : ""}" type="button" role="radio" aria-checked="${on}" data-audio="${a.id}">
      <span class="opt__main"><span class="opt__name">${esc(audioName(a))}${a.preferred ? `<span class="tag">по умолчанию</span>` : ""}</span>
        <span class="opt__meta">${join([a.type === "Оригинал" ? "оригинальная дорожка" : a.type.toLowerCase(), `${a.codec} ${a.channels}`, a.offset ? `сдвиг ${a.offset}` : null])}</span></span>
      <span class="opt__check">${on ? icon("check") : ""}</span>
    </button>`;
  }
  function SubsOpt(s) {
    const on = s.id === state.subs;
    return `<button class="opt${on ? " is-selected" : ""}" type="button" role="radio" aria-checked="${on}" data-subs="${s.id}">
      <span class="opt__main"><span class="opt__name">${esc(s.id === "off" ? "Выключены" : `${s.lang} · ${s.label.toLowerCase()}`)}</span>
        ${s.id === "off" ? "" : `<span class="opt__meta">${join([s.format, s.note])}</span>`}</span>
      <span class="opt__check">${on ? icon("check") : ""}</span>
    </button>`;
  }
  function VersionOpt(v) {
    const on = v.id === state.version;
    return `<button class="opt${on ? " is-selected" : ""}" type="button" role="radio" aria-checked="${on}" data-version="${v.id}">
      <span class="opt__main"><span class="opt__name">${esc(v.label)}</span><span class="opt__meta">${join([v.codec, v.size, v.group])}</span></span>
      <span class="opt__check">${on ? icon("check") : ""}</span>
    </button>`;
  }

  // Выбор до запуска (Jellyfin): одна строка с текущим выбором, раскрывается в три колонки
  function PrefsLine() {
    const a = audioOf(), s = subsOf(), v = versionOf();
    return `<button class="prefs${state.prefsOpen ? " is-open" : ""}" type="button" data-action="prefs" aria-expanded="${state.prefsOpen}" aria-controls="prefs-panel">
      ${icon("sliders-horizontal", { cls: "prefs__ic" })}
      <span class="prefs__text"><span><b>Озвучка:</b> ${esc(audioShort(a))}</span><span><b>Субтитры:</b> ${esc(subsShort(s))}</span><span>${esc(v.label)}</span></span>
      ${icon("caret-down", { cls: "prefs__caret" })}
    </button>`;
  }
  function PrefsPanel() {
    return `<section class="prefs-panel" id="prefs-panel" aria-label="Озвучка, субтитры и версия"${state.prefsOpen ? "" : " hidden"}>
      <div class="prefs-panel__cols">
        <div><h3 class="sheet__title">Озвучка</h3><div class="opts" role="radiogroup" aria-label="Озвучка">${S.audio.map(AudioOpt).join("")}</div></div>
        <div><h3 class="sheet__title">Субтитры</h3><div class="opts" role="radiogroup" aria-label="Субтитры">${S.subtitles.map(SubsOpt).join("")}</div></div>
        <div><h3 class="sheet__title">Версия файла</h3><div class="opts" role="radiogroup" aria-label="Версия">${S.versions.map(VersionOpt).join("")}</div></div>
      </div>
      <p class="prefs-panel__note">${icon("bookmark-simple")}Выбор запоминается для всего сериала. Если в новой серии нет Jaskier — включится AniLibria.</p>
    </section>`;
  }

  function Person(name, role, img) {
    const initials = name.split(" ").map((w) => w[0]).slice(0, 2).join("");
    return `<div class="person">${img ? `<img src="${D.img(img, 200, 200)}" alt="" decoding="async">` : `<span class="person__mono" aria-hidden="true">${esc(initials)}</span>`}<span class="person__name">${esc(name)}</span><span class="person__role">${esc(role)}</span></div>`;
  }

  function TitlePage() {
    const t = SAITO;
    const cur = ep();
    const eps = seasonEpisodes(state.season);
    const watched = eps.filter((e) => e.watched).length;
    const order = [...S.franchise].sort((a, b) => (state.order === "release" ? a.release - b.release : a.chrono - b.chrono));
    const inList = state.list.has(t.id), liked = state.liked.has(t.id);
    const similar = D.shelves.find((s) => s.id === "because-saito").items.map((id) => D.byId[id]);
    return `<div class="page page--title">
      <section class="hero" aria-label="${esc(t.title)}">
        <img class="hero__img" src="${t.backdrop}" alt="" fetchpriority="high">
        <div class="hero__scrim" aria-hidden="true"></div>
        <a class="back only-phone" href="#home" aria-label="Назад">${icon("caret-left")}</a>
        <div class="hero__body">
          <p class="eyebrow">${join([KIND[t.kind], t.format, `${t.seasons}${NB}сезона`, t.studio])}</p>
          <h1 class="display">${esc(t.title)}</h1>
          <p class="hero__original">${esc(t.original)}<span class="native" lang="ja">${esc(t.native)}</span></p>
          <p class="meta">${join([t.year, t.age, rating(t.rating), t.genres.join(", ")])}<span class="badges"><span class="badge">Озвучка</span><span class="badge">Субтитры</span></span></p>
          <p class="hero__overview">${esc(t.overview)}</p>
          <div class="actions actions--title">
            ${PlayBtn(`Продолжить 2×0${cur.n}`, { note: `осталось ${leftMin()}${NB}мин` })}
            ${GhostBtn(inList ? "В списке" : "В список", inList ? "check" : "plus", { action: "list", id: t.id, on: inList, pressed: inList })}
            ${GhostBtn("Трейлер", "film-strip", { action: "toast", msg: "Трейлер второго сезона — 1:42" })}
            <button class="round-btn round-btn--label${liked ? " is-on" : ""}" type="button" data-action="like" data-id="${t.id}" aria-pressed="${liked}" title="Оценить">${icon("thumbs-up", { fill: liked })}<span>${liked ? "Нравится" : "Оценить"}</span></button>
          </div>
          <div class="hero__resume">${Progress(state.pos / duration())}<span>2 сезон, ${cur.n} серия · ${esc(cur.title)}</span></div>
          ${PrefsLine()}
        </div>
      </section>
      ${PrefsPanel()}

      <nav class="subnav scroll-x" aria-label="Разделы страницы">
        <a href="#s-episodes">Серии</a><a href="#s-order">Порядок просмотра</a><a href="#s-similar">Похожее</a><a href="#s-people">Актёры и создатели</a><a href="#s-details">Подробная информация</a>
      </nav>

      <section class="block" id="s-episodes" aria-label="Серии">
        <div class="block__head">
          <h2 class="block__title">Серии</h2>
          <div class="seg" role="radiogroup" aria-label="Сезон">
            ${[1, 2].map((n) => `<button type="button" role="radio" aria-checked="${state.season === n}" data-season-pick="${n}">${n} сезон</button>`).join("")}
          </div>
          <p class="block__note">${watched} из ${eps.length} просмотрено${state.season === 2 ? " · новые серии по средам" : ""}</p>
        </div>
        <div class="eplist">${eps.map((e) => EpisodeRow(e, state.season)).join("")}</div>
      </section>

      <section class="block" id="s-order" aria-label="Порядок просмотра">
        <div class="block__head">
          <h2 class="block__title">Порядок просмотра</h2>
          <div class="seg" role="radiogroup" aria-label="Порядок">
            <button type="button" role="radio" aria-checked="${state.order === "release"}" data-order="release">По выходу</button>
            <button type="button" role="radio" aria-checked="${state.order === "chrono"}" data-order="chrono">По хронологии</button>
          </div>
          ${Arrows()}
        </div>
        <p class="block__lead">${state.order === "release"
          ? "Как выходило в Японии. Так смотрят впервые: OVA не раскрывает загадок первого сезона."
          : "Официальная хронология Studio Kawara: события OVA «Перед рассветом» происходят за год до первого сезона."}</p>
        <div class="row row--franchise scroll-x" data-row>${order.map((f, i) => FranchiseCard(f, i)).join("")}</div>
      </section>

      <section class="block shelf" id="s-similar" aria-label="Похожее">
        ${ShelfHead("Похожее", "Тихая мистика и ночные города")}
        <div class="row row--poster scroll-x" data-row>${similar.map(Poster).join("")}</div>
      </section>

      <section class="block" id="s-people" aria-label="Актёры и создатели">
        <div class="block__head"><h2 class="block__title">Актёры и создатели</h2>${Arrows()}</div>
        <div class="row row--people scroll-x" data-row>
          ${S.cast.map((c) => Person(c.actor, c.character, c.img)).join("")}
          ${S.staff.filter((s) => s.role !== "Студия").map((s) => Person(s.name, s.role)).join("")}
        </div>
      </section>

      <section class="block" id="s-details" aria-label="Подробная информация">
        <h2 class="block__title">Подробная информация</h2>
        <dl class="details">
          <div class="wide"><dt>Оригинальное название</dt><dd>${esc(t.original)}<br><span lang="ja">${esc(t.native)}</span></dd></div>
          <div><dt>Студия</dt><dd>${esc(t.studio)}</dd></div>
          <div><dt>Год и страна</dt><dd>${t.year}, ${esc(t.country)}</dd></div>
          <div><dt>Возраст</dt><dd>${esc(t.age)}</dd></div>
          <div><dt>Жанры</dt><dd>${esc(t.genres.join(", "))}</dd></div>
          <div class="wide"><dt>Сезоны</dt><dd>2 сезона · 24 серии · OVA · фильм в 2026</dd></div>
          <div class="wide"><dt>Озвучка</dt><dd>${S.audio.map((a) => esc(`${audioName(a)} — ${a.codec} ${a.channels}`)).join("<br>")}</dd></div>
          <div class="wide"><dt>Субтитры</dt><dd>${S.subtitles.filter((s) => s.id !== "off").map((s) => esc(`${s.lang} · ${s.label.toLowerCase()} — ${s.format}`)).join("<br>")}</dd></div>
          <div class="wide"><dt>Версии файла</dt><dd>${S.versions.map((v) => esc(`${v.label} — ${v.codec}, ${v.size}`)).join("<br>")}</dd></div>
          <div><dt>Режиссёр</dt><dd>${esc(S.staff[0].name)}</dd></div>
          <div><dt>Музыка</dt><dd>${esc(S.staff[3].name)}</dd></div>
          <div class="wide"><dt>Файлы</dt><dd class="mono">/media/anime/Станция Сайто</dd></div>
        </dl>
      </section>
      <footer class="foot">${GLYPH}<span>Обновлено сегодня в 19:12 · отметки опенинга найдены по совпадению звука</span></footer>
    </div>`;
  }

  // ---------- Плеер ----------

  function subtitleLine() {
    const s = state.subs;
    if (s === "off") return { sign: null, text: null };
    const m = markerAt(state.pos);
    const kind = m && (m.type === "opening" || m.type === "ending") ? "song" : "talk";
    const text = LINES[kind][s === "en" ? "en" : s];
    return { sign: s !== "en" && kind === "talk" && state.pos < 260 ? SIGN : null, text, song: kind === "song" };
  }
  const SubsHTML = () => { const sub = subtitleLine(); return `${sub.sign ? `<span class="sub-sign">${esc(sub.sign)}</span>` : ""}${sub.text ? `<span class="sub-line${sub.song ? " sub-line--song" : ""}">${esc(sub.text)}</span>` : ""}`; };

  // «Пропустить пересказ/опенинг» (Netflix, Prime): крупно справа снизу над таймлайном.
  // Первые 6 секунд отметки видна всегда, потом — только вместе с управлением.
  function SkipBtn() {
    const m = markerAt(state.pos);
    if (!m || m.type === "ending" || m.type === "preview") return "";
    const label = m.type === "recap" ? "Пропустить пересказ" : "Пропустить опенинг";
    return `<button class="skip" type="button" data-action="skip" aria-keyshortcuts="S">
      <span>${label}</span>${icon("arrow-right")}
    </button>`;
  }
  const skipFresh = () => { const m = markerAt(state.pos); return !!m && state.pos - m.start < 6; };

  // В титрах: «Следующая серия» с обратным отсчётом и «Смотреть титры»
  const NEXT_IN = 10;
  function NextUp() {
    const m = markerAt(state.pos), n = nextEp();
    if (!n || !m || (m.type !== "ending" && m.type !== "preview") || state.creditsDismissed) return "";
    const left = Math.max(0, Math.ceil(NEXT_IN - (state.pos - m.start)));
    return `<div class="nextup" role="region" aria-label="Следующая серия">
      <img class="nextup__img" src="${D.img(n.img, 480, 270)}" alt="">
      <div class="nextup__body">
        <p class="nextup__eyebrow">Следующая серия${state.playing ? ` через ${left}${NB}с` : ""}</p>
        <p class="nextup__title">${n.n}. ${esc(n.title)}</p>
        <div class="nextup__actions">
          <button class="btn btn--play btn--sm" type="button" data-action="next">${icon("play", { fill: true })}<span>Следующая серия</span><i class="nextup__count" style="transform:scaleX(${(left / NEXT_IN).toFixed(3)})" aria-hidden="true"></i></button>
          <button class="btn btn--ghost btn--sm" type="button" data-action="credits">Смотреть титры</button>
        </div>
      </div>
    </div>`;
  }

  function Timeline() {
    const dur = duration();
    const ms = markers();
    const cur = markerAt(state.pos);
    return `<div class="tl" id="tl" role="slider" tabindex="0" aria-label="Позиция" aria-valuemin="0" aria-valuemax="${dur}" aria-valuenow="${Math.round(state.pos)}" aria-valuetext="${time(state.pos)} из ${time(dur)}">
      <div class="tl__track">
        <i class="tl__buffer" style="width:${Math.min(100, (state.pos / dur) * 100 + 18).toFixed(2)}%"></i>
        ${ms.map((m) => `<i class="tl__mark tl__mark--${m.type}" style="left:${((m.start / dur) * 100).toFixed(3)}%;width:${(((m.end - m.start) / dur) * 100).toFixed(3)}%" title="${esc(m.label)}: ${time(m.start)}–${time(m.end)}"></i>`).join("")}
        <i class="tl__played" style="width:${((state.pos / dur) * 100).toFixed(3)}%"></i>
        <i class="tl__knob" style="left:${((state.pos / dur) * 100).toFixed(3)}%"></i>
      </div>
      <div class="tl__labels"><span class="tl__time">${time(state.pos)}</span><span class="tl__chapter">${cur ? esc(cur.label) : ""}</span><span class="tl__time tl__time--end">−${time(dur - state.pos)}</span></div>
    </div>`;
  }
  // Превью кадра над таймлайном: живёт вне перерисовки таймлайна, чтобы не мигать
  const TipHTML = (p) => {
    const at = p * duration(), m = markerAt(at);
    return `<span class="tl__thumb" style="background-image:url('${D.img(ep().img, 640, 360)}');background-position:${(p * 100).toFixed(1)}% ${(30 + p * 40).toFixed(1)}%"></span><span class="tl__tiptext">${time(at)}${m ? `<span>${esc(m.label)}</span>` : ""}</span>`;
  };

  // Озвучка и субтитры — одна панель в две колонки (Netflix); версия — под субтитрами
  function SheetAudio() {
    return `<div class="sheet__cols">
      <div><h3 class="sheet__title">Озвучка</h3><div class="opts opts--sheet" role="radiogroup" aria-label="Озвучка">${S.audio.map(AudioOpt).join("")}</div></div>
      <div><h3 class="sheet__title">Субтитры</h3><div class="opts opts--sheet" role="radiogroup" aria-label="Субтитры">${S.subtitles.map(SubsOpt).join("")}</div>
        <h3 class="sheet__title">Версия</h3><div class="opts opts--sheet" role="radiogroup" aria-label="Версия">${S.versions.map(VersionOpt).join("")}</div></div>
    </div>
    <p class="prefs-panel__note">${icon("bookmark-simple")}Запомним для всей «Станции Сайто»</p>`;
  }
  const EpisodesList = () => `<div class="eplist eplist--compact">${S.episodes.map((e) => EpisodeRow(e, S.season, { compact: true, watchedBefore: state.episode })).join("")}</div>`;

  function PlayerPage() {
    const e = ep();
    const a = audioOf();
    const desc = DESC[2][e.n - 1];
    return `<div class="player${state.playing ? " is-playing" : ""}" id="player">
      <div class="frame" id="frame">
        <div class="frame__video">
          <img class="frame__img" src="${D.img(e.img, 1920, 1080)}" alt="">
          <div class="frame__subs" id="subs" aria-live="off">${SubsHTML()}</div>
        </div>
        <button class="frame__hit" type="button" data-action="toggle" aria-label="${state.playing ? "Пауза" : "Смотреть"}"></button>
        <div class="pause-info" aria-hidden="${state.playing}">
          <p class="pause-info__eyebrow">Вы смотрите</p>
          <p class="pause-info__show">${esc(SAITO.title)}</p>
          <p class="pause-info__ep">2 сезон, ${e.n} серия · ${esc(e.title)}</p>
          <p class="pause-info__desc">${esc(desc)}</p>
        </div>
        <div class="pl-top">
          <a class="icon-btn" href="#title" aria-label="Назад к тайтлу">${icon("arrow-left")}</a>
          <div class="pl-top__title"><span class="pl-top__show">${esc(SAITO.title)}</span><span class="pl-top__ep">2 сезон, ${e.n} серия · ${esc(e.title)}</span></div>
        </div>
        <div class="skip-wrap${skipFresh() ? " is-fresh" : ""}" id="skip">${SkipBtn()}</div>
        <div class="nextup-wrap" id="nextup">${NextUp()}</div>
        <div class="pl-bottom">
          <div class="tl-box"><div id="tl-wrap">${Timeline()}</div><div class="tl__tip" id="tl-tip" hidden></div></div>
          <div class="ctrl">
            <div class="ctrl__group">
              <button class="icon-btn icon-btn--lg" type="button" data-action="toggle" id="play-btn" aria-label="${state.playing ? "Пауза" : "Смотреть"}" aria-keyshortcuts="Space">${icon(state.playing ? "pause" : "play", { fill: true })}</button>
              <button class="icon-btn" type="button" data-action="back10" aria-label="Назад на 10 секунд" aria-keyshortcuts="ArrowLeft">${icon("arrow-counter-clockwise")}</button>
              <button class="icon-btn" type="button" data-action="fwd10" aria-label="Вперёд на 10 секунд" aria-keyshortcuts="ArrowRight">${icon("arrow-clockwise")}</button>
              <button class="icon-btn only-desktop" type="button" aria-label="Громкость">${icon("speaker-high")}</button>
            </div>
            <div class="ctrl__group ctrl__group--end">
              <button class="chip-btn" type="button" data-action="speed" id="speed-btn" aria-label="Скорость ${state.speed}×">${icon("gauge")}<span>${String(state.speed).replace(".", ",")}×</span></button>
              <button class="chip-btn${state.sheet === "audio" ? " is-open" : ""}" type="button" data-sheet="audio" aria-expanded="${state.sheet === "audio"}">${icon("subtitles")}<span>${esc(audioShort(a))} · ${esc(subsShort(subsOf()))}</span></button>
              <button class="chip-btn${state.sheet === "episodes" ? " is-open" : ""}" type="button" data-sheet="episodes" aria-expanded="${state.sheet === "episodes"}">${icon("cards")}<span>Серии</span></button>
              <button class="icon-btn" type="button" data-action="next" aria-label="Следующая серия" aria-keyshortcuts="N">${icon("skip-forward", { fill: true })}</button>
              <button class="icon-btn" type="button" aria-label="Во весь экран" data-action="toast" data-msg="Во весь экран — F">${icon("corners-out")}</button>
            </div>
          </div>
        </div>
        <aside class="sheet only-desktop" id="sheet" aria-label="${state.sheet === "episodes" ? "Серии" : "Озвучка и субтитры"}" ${state.sheet ? "" : "hidden"}>
          <div class="sheet__head"><h2 class="sheet__h">${state.sheet === "episodes" ? "2 сезон · серии" : "Озвучка и субтитры"}</h2><button class="icon-btn" type="button" data-sheet="${state.sheet}" aria-label="Закрыть">${icon("x")}</button></div>
          ${state.sheet === "episodes" ? EpisodesList() : state.sheet === "audio" ? SheetAudio() : ""}
        </aside>
      </div>

      <div class="pl-info only-phone">
        <p class="eyebrow">${esc(SAITO.title)} · 2 сезон, ${e.n} серия</p>
        <h1 class="pl-info__title">${esc(e.title)}</h1>
        <p class="pl-info__desc">${esc(desc)}</p>
        <div class="tabs" role="tablist">
          ${[["audio", "Озвучка и субтитры"], ["eps", "Серии"]].map(([id, l]) => `<button type="button" role="tab" aria-selected="${state.phoneTab === id}" data-phone-tab="${id}">${l}</button>`).join("")}
        </div>
        <div class="tabs__panel" role="tabpanel">
          ${state.phoneTab === "audio" ? `<h3 class="sheet__title">Озвучка</h3><div class="opts" role="radiogroup" aria-label="Озвучка">${S.audio.map(AudioOpt).join("")}</div>
              <h3 class="sheet__title">Субтитры</h3><div class="opts" role="radiogroup" aria-label="Субтитры">${S.subtitles.map(SubsOpt).join("")}</div>
              <h3 class="sheet__title">Версия</h3><div class="opts" role="radiogroup" aria-label="Версия">${S.versions.map(VersionOpt).join("")}</div>`
            : EpisodesList()}
        </div>
      </div>
    </div>`;
  }

  // ---------- Обновления плеера без перерисовки ----------

  function updatePlayer() {
    const tl = $("#tl-wrap"), skip = $("#skip"), subs = $("#subs"), next = $("#nextup");
    if (!tl) return;
    tl.innerHTML = Timeline();
    const skipHTML = SkipBtn();
    if (skip.dataset.html !== skipHTML) { skip.innerHTML = skipHTML; skip.dataset.html = skipHTML; }
    skip.classList.toggle("is-fresh", skipFresh());
    next.innerHTML = NextUp();
    subs.innerHTML = SubsHTML();
    const pb = $("#play-btn");
    pb.innerHTML = icon(state.playing ? "pause" : "play", { fill: true });
    pb.setAttribute("aria-label", state.playing ? "Пауза" : "Смотреть");
    const p = $("#player");
    p.classList.toggle("is-playing", state.playing);
    $(".pause-info", p)?.setAttribute("aria-hidden", String(state.playing));
  }

  let ticker = null, last = 0;
  function startTicker() {
    stopTicker();
    last = performance.now();
    ticker = setInterval(() => {
      const now = performance.now();
      const dt = Math.min(0.5, (now - last) / 1000) * state.speed;
      last = now;
      if (!state.playing) return;
      state.pos = Math.min(duration(), state.pos + dt);
      const m = markerAt(state.pos);
      if (state.autoSkip && m && m.type === "opening") { state.pos = m.end; toast("Опенинг пропущен автоматически", { action: "Вернуть", onAction: () => { state.pos = m.start; updatePlayer(); } }); }
      if (m && (m.type === "ending" || m.type === "preview") && !state.creditsDismissed && nextEp() && state.pos - m.start >= NEXT_IN) { nextEpisode(); return; }
      if (state.pos >= duration()) state.playing = false;
      updatePlayer();
    }, 250);
  }
  function stopTicker() { if (ticker) clearInterval(ticker); ticker = null; }

  let idleTimer = null;
  function wake() {
    const p = $("#player");
    if (!p) return;
    p.classList.remove("is-idle");
    clearTimeout(idleTimer);
    idleTimer = setTimeout(() => { if (state.playing && !state.sheet && state.route === "player") p.classList.add("is-idle"); }, 3000);
  }

  function seek(to) {
    state.pos = clamp(to, 0, duration());
    const m = markerAt(state.pos);
    if (!m || (m.type !== "ending" && m.type !== "preview")) state.creditsDismissed = false;
    updatePlayer();
    wake();
  }

  function skip() {
    const m = markerAt(state.pos);
    if (!m || m.type === "ending" || m.type === "preview") return;
    seek(m.end);
    if (m.type === "opening") {
      state.skips++;
      if (state.skips >= 3 && !state.autoSkip) {
        toast(`Вы пропускаете опенинг уже ${state.skips}-ю серию подряд. Пропускать его в «Станции Сайто» автоматически?`, {
          action: "Пропускать", secondary: "Не надо", long: true,
          onAction: () => { state.autoSkip = true; toast("Готово. Изменить можно на странице тайтла"); },
        });
      }
    }
  }

  function nextEpisode() {
    const n = Math.min(12, state.episode + 1);
    if (n === state.episode) return;
    state.episode = n;
    state.pos = 0;
    state.playing = true;
    state.creditsDismissed = false;
    render();
    toast(`2 сезон, ${n} серия · ${ep().title}`);
  }

  // ---------- Меню «⋯» и долгое нажатие ----------

  function closeMenu() { $("#menu-layer")?.remove(); }
  function openMenu(kind, id, anchor) {
    closeMenu();
    const t = D.byId[id];
    const inList = state.list.has(id), liked = state.liked.has(id);
    const items = kind === "cw"
      ? [["play", "Продолжить", "go"], ["info", "Подробнее", "info"], ["check-circle", "Отметить просмотренным", "watched"], ["x-circle", "Убрать из «Продолжить»", "hide"]]
      : [["play", "Смотреть", "go"], [inList ? "check" : "plus", inList ? "Убрать из списка" : "В список", "list"], ["thumbs-up", liked ? "Больше не нравится" : "Нравится", "like"], ["info", "Подробнее", "info"]];
    const layer = document.createElement("div");
    layer.id = "menu-layer";
    layer.className = "menu-layer";
    layer.innerHTML = `<div class="menu-layer__back" data-mclose></div>
      <div class="menu" role="menu" aria-label="${esc(t.title)}">
        <p class="menu__title">${esc(t.title)}</p>
        ${items.map(([ic, l, act]) => `<button class="menu__item" type="button" role="menuitem" data-mact="${act}" data-id="${id}">${icon(ic)}<span>${esc(l)}</span></button>`).join("")}
        <button class="menu__item menu__cancel only-phone" type="button" data-mclose>Отмена</button>
      </div>`;
    document.body.append(layer);
    const menu = $(".menu", layer);
    if (!isPhone() && anchor) {
      const r = anchor.getBoundingClientRect();
      const w = menu.offsetWidth, h = menu.offsetHeight;
      menu.style.left = `${clamp(r.right - w, 12, innerWidth - w - 12)}px`;
      menu.style.top = `${r.bottom + 8 + h > innerHeight ? r.top - h - 8 : r.bottom + 8}px`;
    }
    menu.querySelector(".menu__item")?.focus();
  }

  function toggleList(id) {
    const has = state.list.has(id);
    has ? state.list.delete(id) : state.list.add(id);
    rerender();
    toast(has ? `«${D.byId[id].title}» убрано из списка` : `«${D.byId[id].title}» в вашем списке`);
  }
  function toggleLike(id) {
    const has = state.liked.has(id);
    has ? state.liked.delete(id) : state.liked.add(id);
    rerender();
    if (!has) toast("Учтём в рекомендациях");
  }

  // ---------- Уведомления ----------

  function toast(msg, o = {}) {
    const box = $("#toasts");
    const el = document.createElement("div");
    el.className = "toast" + (o.long ? " toast--long" : "");
    el.innerHTML = `<span>${esc(msg)}</span>${o.secondary ? `<button type="button" class="toast__btn toast__btn--quiet" data-t="no">${esc(o.secondary)}</button>` : ""}${o.action ? `<button type="button" class="toast__btn" data-t="yes">${esc(o.action)}</button>` : ""}`;
    box.append(el);
    const close = () => { el.classList.add("is-out"); setTimeout(() => el.remove(), reduced() ? 0 : 200); };
    el.querySelector('[data-t="yes"]')?.addEventListener("click", () => { o.onAction?.(); close(); });
    el.querySelector('[data-t="no"]')?.addEventListener("click", close);
    setTimeout(close, o.long ? 9000 : 3200);
  }

  // ---------- Отрисовка и события ----------

  function render() {
    const root = $("#root");
    const page = state.route === "title" ? TitlePage() : state.route === "player" ? PlayerPage() : HomePage();
    root.innerHTML = `${IOS}<div class="app" data-route="${state.route}">${state.route !== "player" ? TopNav() : ""}<main id="main">${page}</main></div>${state.route !== "player" ? TabBar() : ""}<div class="home-ind" aria-hidden="true"></div>`;
    document.documentElement.dataset.route = state.route;
    document.title = state.route === "title" ? `${SAITO.title} — DalyCinema` : state.route === "player" ? `${SAITO.title} · 2×0${state.episode} — DalyCinema` : "DalyCinema — Темнота";
    if (state.route === "player") { startTicker(); wake(); } else stopTicker();
    onScroll();
  }
  // Перерисовка без потери места: прокрутка страницы, рядов и панелей сохраняется
  function rerender() {
    const y = window.scrollY;
    const rows = $$("[data-row]").map((el) => el.scrollLeft);
    const panes = $$(".sheet, .tabs__panel").map((el) => el.scrollTop);
    const focusSel = document.activeElement?.dataset?.id && document.activeElement.dataset.act ? `[data-act="${document.activeElement.dataset.act}"][data-id="${document.activeElement.dataset.id}"]` : null;
    render();
    window.scrollTo(0, y);
    $$("[data-row]").forEach((el, i) => (el.scrollLeft = rows[i] || 0));
    $$(".sheet, .tabs__panel").forEach((el, i) => (el.scrollTop = panes[i] || 0));
    if (focusSel) $(focusSel)?.focus();
  }

  function route() {
    const r = location.hash.replace("#", "") || "home";
    if (["home", "title", "player"].includes(r)) {
      if (r !== state.route) { state.route = r; state.sheet = null; closeMenu(); render(); window.scrollTo(0, 0); }
      return;
    }
    const target = document.getElementById(r);
    if (target) target.scrollIntoView({ behavior: reduced() ? "auto" : "smooth", block: "start" });
  }

  function onScroll() {
    const nav = $("#topnav");
    if (nav) nav.classList.toggle("is-solid", window.scrollY > 40);
    document.documentElement.classList.toggle("is-scrolled", window.scrollY > 40);
  }

  let suppressClick = false;
  document.addEventListener("click", (ev) => {
    if (suppressClick) { suppressClick = false; ev.preventDefault(); return; }
    // Меню
    if (ev.target.closest("[data-mclose]")) { closeMenu(); return; }
    const mi = ev.target.closest("[data-mact]");
    if (mi) {
      const { mact, id } = mi.dataset;
      closeMenu();
      if (mact === "go") location.hash = id === "saito" ? "#player" : "#title";
      else if (mact === "info") location.hash = "#title";
      else if (mact === "list") toggleList(id);
      else if (mact === "like") toggleLike(id);
      else if (mact === "watched" || mact === "hide") {
        state.hiddenCW.add(id); rerender();
        toast(mact === "watched" ? `«${D.byId[id].title}» отмечено просмотренным` : `«${D.byId[id].title}» убрано из «Продолжить»`, { action: "Вернуть", onAction: () => { state.hiddenCW.delete(id); rerender(); } });
      }
      return;
    }
    const t = ev.target.closest("button, a");
    if (!t) return;
    const href = t.getAttribute("href");
    if (href && href.startsWith("#s-")) {
      ev.preventDefault();
      document.getElementById(href.slice(1))?.scrollIntoView({ behavior: reduced() ? "auto" : "smooth", block: "start" });
      return;
    }
    const d = t.dataset;
    if (d.menu) { openMenu(d.menu, d.id, t); return; }
    if (d.act === "list") { toggleList(d.id); return; }
    if (d.act === "like") { toggleLike(d.id); return; }
    if (d.scroll) {
      const row = t.closest(".shelf, .block")?.querySelector("[data-row]");
      if (row) row.scrollBy({ left: Number(d.scroll) * row.clientWidth * 0.8, behavior: reduced() ? "auto" : "smooth" });
      return;
    }
    if (d.seasonPick) { state.season = Number(d.seasonPick); rerender(); return; }
    if (d.order) { state.order = d.order; rerender(); return; }
    if (d.audio || d.subs || d.version) {
      if (d.audio) state.audio = d.audio;
      if (d.subs) state.subs = d.subs;
      if (d.version) state.version = d.version;
      rerender();
      if (d.audio) { const a = audioOf(); toast(`Озвучка: ${audioName(a)} — ${a.codec} ${a.channels}. Запомним для всего сериала`); }
      return;
    }
    if (d.ep) {
      const season = Number(d.season);
      if (season === S.season) { state.episode = Number(d.ep); state.pos = state.episode === 7 ? S.position : 0; }
      state.playing = true;
      state.sheet = null;
      state.creditsDismissed = false;
      if (state.route === "player") { render(); toast(`2 сезон, ${state.episode} серия · ${ep().title}`); } else location.hash = "#player";
      return;
    }
    if (d.sheet) { state.sheet = state.sheet === d.sheet ? null : d.sheet; render(); return; }
    if (d.phoneTab) { state.phoneTab = d.phoneTab; rerender(); return; }
    switch (d.action) {
      case "toggle": state.playing = !state.playing; updatePlayer(); wake(); if (state.sheet) { state.sheet = null; render(); } break;
      case "back10": seek(state.pos - 10); break;
      case "fwd10": seek(state.pos + 10); break;
      case "skip": skip(); break;
      case "next": nextEpisode(); break;
      case "credits": state.creditsDismissed = true; updatePlayer(); break;
      case "speed": {
        state.speed = SPEEDS[(SPEEDS.indexOf(state.speed) + 1) % SPEEDS.length];
        const b = $("#speed-btn"); b.querySelector("span").textContent = `${String(state.speed).replace(".", ",")}×`; b.setAttribute("aria-label", `Скорость ${state.speed}×`);
        toast(`Скорость ${String(state.speed).replace(".", ",")}×`); wake(); break;
      }
      case "prefs": state.prefsOpen = !state.prefsOpen; rerender(); if (state.prefsOpen) $("#prefs-panel")?.scrollIntoView({ behavior: reduced() ? "auto" : "smooth", block: "nearest" }); break;
      case "list": toggleList(d.id); break;
      case "like": toggleLike(d.id); break;
      case "toast": ev.preventDefault(); toast(d.msg); break;
    }
  });

  // Правый клик по карточке открывает то же меню, что «⋯»; на телефоне — долгое нажатие
  document.addEventListener("contextmenu", (ev) => {
    const card = ev.target.closest("[data-card]");
    if (!card) return;
    ev.preventDefault();
    openMenu(card.dataset.cw ? "cw" : "card", card.dataset.card, card.querySelector(".card__media"));
  });
  let pressTimer = null;
  document.addEventListener("pointerdown", (ev) => {
    const card = ev.target.closest("[data-card]");
    if (!card || ev.pointerType !== "touch") return;
    const sx = ev.clientX, sy = ev.clientY;
    const cancel = () => { clearTimeout(pressTimer); card.removeEventListener("pointermove", move); card.removeEventListener("pointerup", cancel); };
    const move = (e) => { if (Math.hypot(e.clientX - sx, e.clientY - sy) > 10) cancel(); };
    card.addEventListener("pointermove", move);
    card.addEventListener("pointerup", cancel);
    pressTimer = setTimeout(() => { cancel(); suppressClick = true; navigator.vibrate?.(10); openMenu(card.dataset.cw ? "cw" : "card", card.dataset.card, card.querySelector(".card__media")); }, 500);
  });

  // Таймлайн: клик — перемотка, перетаскивание — перемотка с превью кадра
  function showTip(clientX) {
    const tl = $("#tl"), tip = $("#tl-tip");
    if (!tl || !tip) return;
    const r = tl.querySelector(".tl__track").getBoundingClientRect();
    const p = clamp((clientX - r.left) / r.width, 0, 1);
    tip.hidden = false;
    tip.style.left = `${clamp(p * r.width, 90, r.width - 90)}px`;
    tip.innerHTML = TipHTML(p);
  }
  document.addEventListener("pointerdown", (ev) => {
    const tl = ev.target.closest(".tl");
    if (!tl) return;
    const r = tl.querySelector(".tl__track").getBoundingClientRect();
    const go = (x) => { seek(((x - r.left) / r.width) * duration()); showTip(x); };
    go(ev.clientX);
    const move = (e) => go(e.clientX);
    const up = () => { window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); if (!$("#tl:hover")) $("#tl-tip")?.setAttribute("hidden", ""); };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  });
  document.addEventListener("pointermove", (ev) => {
    if (state.route === "player") wake();
    if (ev.pointerType === "touch") return;
    if (ev.target.closest?.(".tl")) showTip(ev.clientX);
    else $("#tl-tip")?.setAttribute("hidden", "");
  });

  document.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape" && $("#menu-layer")) { closeMenu(); return; }
    if (ev.key === "Escape" && state.sheet) { state.sheet = null; render(); return; }
    if (ev.key === "Escape" && state.prefsOpen) { state.prefsOpen = false; rerender(); return; }
    if (ev.target.closest("input, textarea")) return;
    if (ev.key === "/" && state.route !== "player") { ev.preventDefault(); toast("Поиск — в следующих макетах"); return; }
    if (state.route !== "player") return;
    if (ev.code === "Space") { ev.preventDefault(); state.playing = !state.playing; updatePlayer(); wake(); }
    else if (ev.key === "ArrowLeft") { ev.preventDefault(); seek(state.pos - 10); }
    else if (ev.key === "ArrowRight") { ev.preventDefault(); seek(state.pos + 10); }
    else if (ev.key.toLowerCase() === "s" || ev.key.toLowerCase() === "ы") skip();
    else if (ev.key.toLowerCase() === "n" || ev.key.toLowerCase() === "т") nextEpisode();
    else wake();
  });
  document.addEventListener("touchstart", () => { if (state.route === "player") wake(); }, { passive: true });
  window.addEventListener("scroll", onScroll, { passive: true });
  window.addEventListener("hashchange", route);
  window.addEventListener("resize", closeMenu);

  // Для снимков и проверок: перемотать плеер к нужной секунде
  window.DCA = { seek: (t) => seek(t), pause: () => { state.playing = false; updatePlayer(); } };

  state.route = ["home", "title", "player"].includes(location.hash.slice(1)) ? location.hash.slice(1) : "home";
  render();
})();

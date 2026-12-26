// DalyCinema — направление В «Проектор».
// Свет как смысл: кадр светит на стены зала, луч освещает то, на что смотришь.
(function () {
  "use strict";

  const D = window.DC;
  const S = D.saito;
  const saito = D.byId.saito;

  const isPhone = () => matchMedia("(max-width: 699px)").matches;
  const reduced = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
  const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  const icon = (name, o = {}) => `<i class="${o.fill ? "ph-fill" : "ph"} ph-${name}${o.cls ? " " + o.cls : ""}" aria-hidden="true"></i>`;
  const plural = (n, [one, few, many]) => {
    const a = Math.abs(n) % 100, b = a % 10;
    if (a > 10 && a < 20) return many;
    if (b > 1 && b < 5) return few;
    if (b === 1) return one;
    return many;
  };
  const time = (sec) => {
    sec = Math.max(0, Math.round(sec));
    const h = Math.floor(sec / 3600), m = Math.floor((sec % 3600) / 60), s = sec % 60;
    return h ? `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}` : `${m}:${String(s).padStart(2, "0")}`;
  };
  const kindLabel = { film: "Фильм", series: "Сериал", anime: "Аниме" };

  // Знак «Проектор»: экран, луч-плей, объектив
  const GLYPH = `<svg class="glyph" viewBox="0 0 100 100" aria-hidden="true"><g fill="currentColor" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round">
      <path d="M19 25V75" fill="none" stroke-width="10.5"/><path d="M35 31V69L66 50Z" stroke-width="8"/><circle cx="82" cy="50" r="7.5" stroke="none"/></g></svg>`;
  const Logo = () => `<a class="logo" href="#home" aria-label="DalyCinema — на главную">${GLYPH}<span>DalyCinema</span></a>`;

  const IOS = `<div class="ios-status" aria-hidden="true"><span>21:40</span><span class="ios-status__icons">
      <svg width="18" height="12" viewBox="0 0 18 12" fill="#fff"><rect x="0" y="7.5" width="3" height="4.5" rx="1"/><rect x="5" y="5" width="3" height="7" rx="1"/><rect x="10" y="2.5" width="3" height="9.5" rx="1"/><rect x="15" y="0" width="3" height="12" rx="1"/></svg>
      <svg width="16" height="12" viewBox="0 0 16 12" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><path d="M1.6 4.4a9.4 9.4 0 0 1 12.8 0"/><path d="M4.2 7.1a5.6 5.6 0 0 1 7.6 0"/><circle cx="8" cy="10" r="1.4" fill="#fff" stroke="none"/></svg>
      <svg width="27" height="13" viewBox="0 0 27 13"><rect x=".5" y=".5" width="23" height="12" rx="3.6" fill="none" stroke="#fff" stroke-opacity=".4"/><rect x="2" y="2" width="15" height="9" rx="2.2" fill="#fff"/><path d="M25 4.4v4.2c.8-.3 1.4-1.1 1.4-2.1s-.6-1.8-1.4-2.1z" fill="#fff" fill-opacity=".45"/></svg>
    </span></div>`;

  // ---------- Состояние ----------

  const routes = ["home", "title", "player"];
  const state = {
    route: "home",
    season: S.season,
    order: "release",
    audio: S.audio.find((a) => a.preferred).id,
    subs: "signs",
    version: S.versions.find((v) => v.selected).id,
    episode: S.episodes.find((e) => e.current).n,
    pos: S.position,
    playing: true,
    volume: 0.8,
    pop: null,          // "tracks" | "version" | "speed" | "episodes" | null
    controls: true,
    speed: 1,
    creditsDismissed: false,
    tracksOpen: false,
    menu: null,
    list: new Set(),
    liked: new Set(),
    hidden: new Set(),
  };
  let controlsTimer = 0;
  let tickTimer = 0;

  const ep = () => S.episodes.find((e) => e.n === state.episode);
  const audioOf = (id = state.audio) => S.audio.find((a) => a.id === id);
  const subsOf = (id = state.subs) => S.subtitles.find((s) => s.id === id);
  const versionOf = (id = state.version) => S.versions.find((v) => v.id === id);
  const duration = () => (ep().runtime === 24 ? S.episodeDuration : ep().runtime * 60);
  // Отметки текущей серии: пересказ только там, где он есть; у последней серии нет опенинга
  function markers() {
    const e = ep();
    return S.markers.filter((m) => {
      if (m.type === "recap") return e.n === 7 || e.recap;
      if (m.type === "opening") return !e.noOpening;
      return true;
    }).map((m) => {
      if (e.n === 7 || m.type === "recap" || m.type === "opening") return m;
      // Конец серии сдвигается вместе с длительностью
      const shift = duration() - S.episodeDuration;
      return { ...m, start: m.start + shift, end: m.end + shift };
    });
  }
  const activeMarker = () => markers().find((m) => state.pos >= m.start && state.pos < (m.type === "ending" || m.type === "preview" ? m.end : m.end - 2));

  // ---------- Свет кадра ----------
  // Средний цвет кадра с перевесом в сторону насыщенных пикселей: им «светятся стены»

  const ambientCache = new Map();
  function ambientOf(url) {
    if (ambientCache.has(url)) return ambientCache.get(url);
    const p = new Promise((resolve) => {
      const im = new Image();
      im.crossOrigin = "anonymous";
      im.onload = () => {
        try {
          const c = document.createElement("canvas");
          c.width = 32; c.height = 18;
          const g = c.getContext("2d", { willReadFrequently: true });
          g.drawImage(im, 0, 0, 32, 18);
          const px = g.getImageData(0, 0, 32, 18).data;
          let r = 0, gg = 0, b = 0, w = 0;
          for (let i = 0; i < px.length; i += 4) {
            const R = px[i], G = px[i + 1], B = px[i + 2];
            const mx = Math.max(R, G, B), mn = Math.min(R, G, B);
            const sat = mx ? (mx - mn) / mx : 0, lum = mx / 255;
            const k = 0.15 + sat * 1.6 * lum + lum * 0.4;
            r += R * k; gg += G * k; b += B * k; w += k;
          }
          r /= w; gg /= w; b /= w;
          // Поднять яркость до «света»: тон кадра, а не его грязь
          const mx = Math.max(r, gg, b, 1), scale = Math.min(2.4, 200 / mx);
          resolve(`rgb(${Math.round(r * scale)} ${Math.round(gg * scale)} ${Math.round(b * scale)})`);
        } catch { resolve(null); }
      };
      im.onerror = () => resolve(null);
      im.src = url.replace(/\/\d+\/\d+$/, "/64/36");
    });
    ambientCache.set(url, p);
    return p;
  }
  async function setAmbient(url) {
    const col = await ambientOf(url);
    document.documentElement.style.setProperty("--amb", col || "#8a6a45");
  }

  // ---------- Компоненты ----------

  const Btn = (label, o = {}) => `<button class="btn btn--${o.kind || "secondary"}${o.size ? " btn--" + o.size : ""}" type="button"${o.attrs || ""}>${o.icon ? icon(o.icon, { fill: o.fillIcon }) : ""}<span>${esc(label)}</span></button>`;
  const IconBtn = (name, label, o = {}) => `<button class="icon-btn${o.size ? " icon-btn--" + o.size : ""}${o.cls ? " " + o.cls : ""}" type="button" aria-label="${esc(label)}" title="${esc(label)}"${o.attrs || ""}>${icon(name, { fill: o.fill })}</button>`;
  const rating = (t) => t.rating.toFixed(1).replace(".", ",");
  const hrefOf = (id) => (id === "saito" ? "#title" : "#home");

  function Meta(t) {
    const parts = [t.year, t.country, t.genres.slice(0, 2).join(", ")];
    if (t.kind === "film" || t.format === "Фильм") parts.push(`${Math.floor(t.runtime / 60)} ч ${t.runtime % 60} мин`);
    else parts.push(`${t.seasons} ${plural(t.seasons, ["сезон", "сезона", "сезонов"])}`);
    return `<div class="meta">${parts.filter(Boolean).map((p) => `<span>${esc(p)}</span>`).join("")}<span class="meta__age">${esc(t.age)}</span><span class="meta__rating">${icon("star", { fill: true })}${rating(t)}</span></div>`;
  }

  // Постер (Netflix/Prime): на компьютере наведение или фокус показывает быстрые действия и мету,
  // на телефоне те же действия — долгим нажатием. Луч «Проектора» — только отделка наведения.
  function Poster(t, o = {}) {
    const inList = state.list.has(t.id), liked = state.liked.has(t.id);
    return `<div class="poster" data-card="${t.id}" data-kind="poster">
      <div class="poster__media">
        <a class="poster__frame" href="${hrefOf(t.id)}" aria-label="${esc(t.title)}, ${kindLabel[t.kind].toLowerCase()}, ${t.year}"><img src="${t.poster}" alt="" loading="lazy" decoding="async"><span class="poster__beam"></span>
          ${o.badge ? `<span class="poster__badge">${esc(o.badge)}</span>` : ""}</a>
        <div class="poster__quick">
          <div class="poster__acts">
            ${IconBtn("play", "Смотреть", { fill: true, cls: "icon-btn--solid", attrs: ` data-action="quick-play" data-id="${t.id}"` })}
            ${IconBtn(inList ? "check" : "plus", inList ? "Убрать из списка" : "В список", { cls: "icon-btn--ring", attrs: ` data-action="quick-list" data-id="${t.id}" aria-pressed="${inList}"` })}
            ${IconBtn("thumbs-up", liked ? "Нравится — снять" : "Нравится", { fill: liked, cls: "icon-btn--ring", attrs: ` data-action="quick-like" data-id="${t.id}" aria-pressed="${liked}"` })}
          </div>
          <p class="poster__meta"><span class="poster__rating">${icon("star", { fill: true })}${rating(t)}</span> · ${esc(t.age)} · ${esc(t.genres[0])}</p>
          <p class="poster__line">${esc(t.overview)}</p>
        </div>
      </div>
      <a class="poster__title" href="${hrefOf(t.id)}" tabindex="-1">${esc(t.title)}</a>
      <span class="poster__sub">${kindLabel[t.kind]} · ${t.year}</span>
    </div>`;
  }

  // Продолжить просмотр (Netflix/Apple TV): кадр 16:9, прогресс, «2 сезон · 7 серия», «осталось 22 мин» и «⋯»
  function Resume(c) {
    const t = D.byId[c.id];
    const href = c.id === "saito" ? "#player" : "#home";
    return `<div class="resume" data-card="${c.id}" data-kind="resume">
      <a class="resume__frame" href="${href}" aria-label="Продолжить: ${esc(t.title)}, ${esc(c.label)}, ${esc(c.left)}"${c.id === "saito" ? "" : ` data-soon="Плеер «${esc(t.title)}»"`}><img src="${D.img(c.img, 640, 360)}" alt="" loading="lazy" decoding="async"><span class="poster__beam"></span>
        <span class="resume__play">${icon("play", { fill: true })}</span>
        <span class="progress"><i style="width:${Math.round(c.progress * 100)}%"></i></span></a>
      <div class="resume__text"><span class="resume__title">${esc(t.title)}</span><span class="resume__sub">${esc(c.label === "Фильм" ? "Фильм" : c.label)}</span><span class="resume__left">${esc(c.left)}</span></div>
      ${IconBtn("dots-three", `Ещё: ${t.title}`, { cls: "resume__more", attrs: ` data-action="menu" data-kind="resume" data-id="${c.id}" aria-haspopup="menu"` })}
    </div>`;
  }

  function ShelfHead(title, reason, o = {}) {
    return `<header class="shelf__head"><div class="shelf__titles"><div class="shelf__row"><h2 class="shelf__title">${esc(title)}</h2>
        ${o.all === false ? "" : `<a class="shelf__all" href="#home" data-soon="Все: ${esc(title)}">Все${icon("caret-right")}</a>`}</div>
        ${reason ? `<p class="shelf__reason">${icon(o.reasonIcon || "lightbulb")}${esc(reason)}</p>` : ""}</div>
      <div class="shelf__nav">${IconBtn("caret-left", "Назад", { cls: "icon-btn--ring", attrs: ' data-action="scroll" data-dir="-1"' })}${IconBtn("caret-right", "Вперёд", { cls: "icon-btn--ring", attrs: ' data-action="scroll" data-dir="1"' })}</div></header>`;
  }

  // ---------- Оболочка: верхняя навигация (Netflix/Prime), поиск в один клик ----------

  function Topbar() {
    const active = state.route === "title" ? "anime" : "home";
    const items = D.nav.filter((n) => n.id !== "search");
    return `<header class="topbar" id="topbar">
      <div class="topbar__in">
        ${Logo()}
        <nav class="topnav" aria-label="Разделы">${items.map((n) => `<a class="topnav__item${n.id === active ? " is-active" : ""}" href="#${n.id === "anime" ? "title" : n.id === "home" ? "home" : n.id}" ${n.id === "anime" || n.id === "home" ? "" : `data-soon="${esc(n.label)}"`}${n.id === active ? ' aria-current="page"' : ""}>${esc(n.label)}</a>`).join("")}</nav>
        <div class="topbar__right">
          <label class="search"><span class="sr">Поиск</span>${icon("magnifying-glass")}<input type="search" placeholder="Фильмы, аниме, люди" autocomplete="off"><kbd>⌘K</kbd></label>
          <a class="icon-btn topbar__search" href="#home" aria-label="Поиск" data-soon="Поиск">${icon("magnifying-glass")}</a>
          ${IconBtn("download-simple", "Загрузки: 2 идут", { cls: "has-dot topbar__dl", attrs: ' data-soon="Загрузки"' })}
          <button class="avatar" type="button" aria-label="Профиль: ${esc(D.user.name)}" data-soon="Профили">${esc(D.user.initial)}</button>
        </div>
      </div>
    </header>`;
  }

  function TabBar() {
    const active = state.route === "title" ? "anime" : "home";
    const tabs = [["home", "Главная", "house", "#home"], ["search", "Поиск", "magnifying-glass", null], ["anime", "Аниме", "sparkle", "#title"], ["library", "Медиатека", "books", null], ["downloads", "Загрузки", "download-simple", null]];
    return `<nav class="tabbar" aria-label="Разделы"><div class="tabbar__row">${tabs.map(([id, label, ic, href]) =>
      `<a class="tabbar__item${id === active ? " is-active" : ""}" href="${href || "#" + state.route}"${href ? "" : ` data-soon="${label}"`}${id === active ? ' aria-current="page"' : ""}>${icon(ic, { fill: id === active })}<span>${label}</span></a>`).join("")}</div></nav>`;
  }

  function Shell(page) {
    return `${IOS}<div class="app" data-route="${state.route}">${state.route === "player" ? "" : Topbar()}<main class="page" id="page">${page}</main></div>${state.route === "player" ? "" : TabBar()}<div class="home-ind" aria-hidden="true"></div>`;
  }

  // ---------- Главная ----------

  // Герой (Netflix/Apple TV): название, мета, одна строка причины, «Продолжить» и «Подробнее»
  function Spotlight() {
    const t = D.byId[D.spotlight.id];
    const cw = D.continueWatching.find((c) => c.id === t.id);
    return `<section class="hero" aria-label="В центре внимания">
      <div class="hero__frame"><img src="${t.backdrop}" alt="" decoding="async" fetchpriority="high"></div>
      <div class="hero__body">
        <p class="eyebrow">${GLYPH}${esc(D.spotlight.reason)}</p>
        <h1 class="display">${esc(t.title)}</h1>
        ${Meta(t)}
        <p class="hero__overview">${esc(t.overview)}</p>
        <div class="hero__actions">
          <button class="btn btn--primary btn--lg btn--resume" type="button" data-soon="Плеер «Северного света»">${icon("play", { fill: true })}<span>${cw ? "Продолжить 1×04" : "Смотреть"}</span>${cw ? `<span class="btn__aside">${esc(cw.left.replace("осталось ", ""))}</span><span class="btn__progress"><i style="width:${cw.progress * 100}%"></i></span>` : ""}</button>
          ${Btn("Подробнее", { kind: "secondary", size: "lg", icon: "info", attrs: ' data-soon="Страница «Северного света»"' })}
        </div>
      </div>
    </section>`;
  }

  function HomePage() {
    const cw = D.continueWatching.filter((c) => !state.hidden.has(c.id));
    return `<div class="home">
      ${Spotlight()}
      <div class="home__shelves">
        ${cw.length ? `<section class="shelf shelf--resume" aria-label="Продолжить просмотр">
          ${ShelfHead("Продолжить просмотр", "", { all: false })}
          <div class="row row--resume scroll-x" data-row>${cw.map(Resume).join("")}</div>
        </section>` : ""}
        ${D.shelves.map((s, i) => `<section class="shelf" aria-label="${esc(s.title)}">
          ${ShelfHead(s.title, s.reason, { reasonIcon: ["sparkle", "film-reel", "calendar-blank", "clock-counter-clockwise", "diamond"][i] })}
          <div class="row row--posters scroll-x" data-row>${s.items.map((id) => Poster(D.byId[id], { badge: s.id === "anime-season" && id === "saito" ? "Новая серия" : s.id === "added" && id === "height" ? "4K" : null })).join("")}</div>
        </section>`).join("")}
      </div>
      <footer class="foot">${GLYPH}<span>DalyCinema на вашем сервере · 1 284 тайтла · 6,2 ТБ</span></footer>
    </div>`;
  }

  // ---------- Страница тайтла ----------

  // Описания серий второго сезона (в данных их нет)
  const SYNOPSIS = {
    1: "Весной на станции Сайто снова пропадает пассажир — и впервые Мио знает его имя.",
    2: "В новом расписании появляется поезд без номера. Его отправление — 23:58.",
    3: "В мае перрон заносит снегом. Следы на нём ведут только в одну сторону.",
    4: "Радиорубка станции ловит объявления, которые ещё не прозвучали.",
    5: "Мио находит билет на последний поезд, купленный на её имя тридцать лет назад.",
    6: "Каждую ночь станция замирает ровно на семь минут. Мио решает не спать.",
    7: "Мио садится в последний поезд сама, чтобы увидеть, куда он увозит. В туннеле гаснет свет — и в вагоне становится на одного пассажира больше.",
    8: "Поезд останавливается на станции, которой нет ни на одной карте.",
    9: "Смотритель наконец рассказывает, почему он помнит всех пропавших.",
    10: "Впервые за тридцать лет последний поезд идёт в обратную сторону.",
    11: "Все, кого увёз поезд, в одну ночь возвращаются на перрон.",
    12: "Мио покупает билет на последний рейс.",
  };
  // Озвучка Jaskier выходит с отставанием: у двух последних серий пока только субтитры (как на Crunchyroll)
  const hasDub = (n) => n <= 10;

  function FranchiseOrder() {
    const list = [...S.franchise].sort((a, b) => (state.order === "release" ? a.release - b.release : a.chrono - b.chrono));
    return `<div class="franchise" role="list">${list.map((f, i) => {
      const done = f.watched >= f.episodes && !f.upcoming;
      const part = !done && f.watched > 0;
      const note = state.order === "chrono" && f.id === "ova" ? "события до 1 сезона" : state.order === "release" && f.id === "ova" ? "по хронологии — первая" : f.upcoming ? "выйдет весной 2026" : "";
      return `<div class="franchise__item${f.id === "s2" ? " is-current" : ""}" role="listitem">
        <span class="franchise__n">${i + 1}</span>
        <span class="franchise__art"><img src="${D.img(f.img, 320, 180)}" alt="" loading="lazy" decoding="async"></span>
        <span class="franchise__text"><b>${esc(f.label)}</b><span>${esc(f.format)} · ${f.year}${f.episodes > 1 ? ` · ${f.episodes} ${plural(f.episodes, ["серия", "серии", "серий"])}` : ""}</span>${note ? `<em>${esc(note)}</em>` : ""}</span>
        <span class="franchise__state">${done ? `${icon("check-circle", { fill: true })}<span class="sr">Просмотрено</span>` : part ? `<span class="ring" style="--p:${f.watched / f.episodes}"><span class="sr">Просмотрено ${f.watched} из ${f.episodes}</span></span>` : f.upcoming ? icon("clock") : ""}</span>
      </div>`;
    }).join("")}</div>`;
  }

  // Строка серии (Netflix/Apple TV + Crunchyroll): кадр, номер, название, длительность, описание,
  // просмотрено или прогресс, значки «Озвучка» и «Субтитры»
  function EpisodeRow(e, o = {}) {
    const cur = e.n === state.episode && state.season === 2;
    const pr = cur ? state.pos / duration() : e.progress || 0;
    const left = cur ? Math.round((duration() - state.pos) / 60) : 0;
    const desc = e.desc ?? SYNOPSIS[e.n];
    const langs = e.dub ?? hasDub(e.n);
    return `<a class="episode${cur ? " is-current" : ""}${e.watched ? " is-watched" : ""}${o.compact ? " episode--compact" : ""}" href="#player" data-episode="${e.n}" aria-label="Серия ${e.n}: ${esc(e.title)}${e.watched ? ", просмотрено" : cur ? `, осталось ${left} мин` : ""}">
      <span class="episode__art"><img src="${D.img(e.img, 400, 225)}" alt="" loading="lazy" decoding="async"><span class="poster__beam"></span>
        <span class="resume__play">${icon("play", { fill: true })}</span>
        ${pr ? `<span class="progress"><i style="width:${Math.max(4, pr * 100)}%"></i></span>` : ""}
        ${e.watched ? `<span class="episode__seen">${icon("check", {})}<span class="sr">Просмотрено</span></span>` : ""}</span>
      <span class="episode__text">
        <span class="episode__top"><span class="episode__n">${e.n}.</span><span class="episode__title">${esc(e.title)}</span><span class="episode__dur">${cur ? `осталось ${left} мин` : `${e.runtime} мин`}</span></span>
        ${o.compact ? "" : `<span class="episode__desc">${esc(desc)}</span>`}
        <span class="episode__meta">${cur ? `<span class="episode__now">Продолжить</span>` : ""}${langs ? `<span class="tag">Озвучка</span>` : ""}<span class="tag">Субтитры</span>${e.recap ? `<span class="tag tag--plain">пересказ в начале</span>` : ""}${e.noOpening ? `<span class="tag tag--plain">без опенинга</span>` : ""}</span>
      </span>
    </a>`;
  }

  function AudioList(o = {}) {
    return `<div class="choice" role="radiogroup" aria-label="Озвучка">${S.audio.map((a) => `<button class="choice__item${a.id === state.audio ? " is-selected" : ""}" type="button" role="radio" aria-checked="${a.id === state.audio}" data-action="audio" data-id="${a.id}">
      <span class="choice__radio"></span>
      <span class="choice__text"><b>${esc(a.lang)} · ${esc(a.studio)}</b><span>${esc(a.type)} · ${esc(a.codec)} ${esc(a.channels)}${o.compact ? "" : ` · ${esc(a.source)}`}</span></span>
      <span class="choice__tags">${a.preferred ? `<span class="tag tag--amber">по умолчанию</span>` : ""}${a.offset ? `<span class="tag" title="Сдвиг синхронизации с этим видео">${icon("timer")}${esc(a.offset)}</span>` : ""}</span>
    </button>`).join("")}</div>`;
  }

  function SubsList() {
    return `<div class="choice" role="radiogroup" aria-label="Субтитры">${S.subtitles.map((s) => `<button class="choice__item${s.id === state.subs ? " is-selected" : ""}" type="button" role="radio" aria-checked="${s.id === state.subs}" data-action="subs" data-id="${s.id}">
      <span class="choice__radio"></span>
      <span class="choice__text"><b>${s.lang ? esc(s.lang) + " · " : ""}${esc(s.label)}</b>${s.format ? `<span>${esc(s.format)}${s.note ? " · " + esc(s.note) : ""}</span>` : ""}</span>
    </button>`).join("")}</div>`;
  }

  function VersionList() {
    return `<div class="choice" role="radiogroup" aria-label="Версия">${S.versions.map((v) => `<button class="choice__item${v.id === state.version ? " is-selected" : ""}" type="button" role="radio" aria-checked="${v.id === state.version}" data-action="version" data-id="${v.id}">
      <span class="choice__radio"></span>
      <span class="choice__text"><b>${esc(v.label)}</b><span>${esc(v.codec)} · ${esc(v.size)} · ${esc(v.group)}</span></span>
    </button>`).join("")}</div>`;
  }

  // Выбор до запуска (Jellyfin): одна строка «Озвучка · Субтитры · Версия», по нажатию раскрывается
  function TrackLine() {
    const a = audioOf(), s = subsOf(), v = versionOf();
    return `<button class="trackline" type="button" data-action="tracks-open" aria-expanded="${state.tracksOpen}" aria-controls="tracks-panel">
      <span class="trackline__item">${icon("speaker-high")}<span>Озвучка: <b>${esc(a.studio)}</b></span></span>
      <span class="trackline__item">${icon("subtitles")}<span>Субтитры: <b>${s.id === "off" ? "выключены" : esc(s.label.toLowerCase())}</b></span></span>
      <span class="trackline__item">${icon("film-strip")}<b>${esc(v.label)}</b></span>
      <span class="trackline__edit">${state.tracksOpen ? "Свернуть" : "Изменить"}${icon(state.tracksOpen ? "caret-up" : "caret-down")}</span>
    </button>`;
  }

  function TitlePage() {
    const t = saito;
    const e = ep();
    const left = Math.round((duration() - state.pos) / 60);
    const inList = state.list.has("saito"), liked = state.liked.has("saito");
    const seasons = [{ n: 1, label: "1 сезон" }, { n: 2, label: "2 сезон" }];
    const s1 = ["Последний поезд", "Билет без даты", "Мио помнит", "Смотритель", "Пустой перрон", "Радиорубка", "Снег в июле", "Обходчик", "Два расписания", "Туман на путях", "Кто остался", "Первый рейс"];
    const eps = state.season === 2 ? S.episodes : S.episodes.map((x, i) => ({ ...x, n: i + 1, watched: true, current: false, progress: 0, recap: false, noOpening: false, title: s1[i], dub: true, desc: "Первый сезон: Мио впервые замечает, что пассажиры последнего поезда исчезают из памяти всех, кроме неё." }));
    const watched = eps.filter((x) => x.watched).length;
    return `<div class="title">
      <section class="hero hero--title" aria-label="${esc(t.title)}">
        <div class="hero__frame"><img src="${t.backdrop}" alt="" decoding="async" fetchpriority="high"></div>
        <div class="hero__body">
          <p class="eyebrow">${icon("sparkle", { fill: true })}Аниме · ${esc(t.format)} · ${esc(t.studio)}</p>
          <h1 class="display">${esc(t.title)}</h1>
          <p class="original">${esc(t.original)} · <span lang="ja">${esc(t.native)}</span></p>
          ${Meta(t)}
          <p class="hero__overview">${esc(t.overview)}</p>
          <div class="hero__actions hero__actions--title">
            <a class="btn btn--primary btn--lg btn--resume" href="#player">${icon("play", { fill: true })}<span>Продолжить ${S.season}×${String(e.n).padStart(2, "0")}</span><span class="btn__aside">осталось ${left} мин</span><span class="btn__progress"><i style="width:${(state.pos / duration()) * 100}%"></i></span></a>
            <div class="acts">
              <button class="act" type="button" data-action="quick-list" data-id="saito" aria-pressed="${inList}">${icon(inList ? "check" : "plus")}<span>${inList ? "В списке" : "В список"}</span></button>
              <button class="act" type="button" data-soon="Трейлер">${icon("film-slate")}<span>Трейлер</span></button>
              <button class="act" type="button" data-action="quick-like" data-id="saito" aria-pressed="${liked}">${icon("thumbs-up", { fill: liked })}<span>${liked ? "Нравится" : "Оценить"}</span></button>
            </div>
          </div>
          ${TrackLine()}
        </div>
      </section>

      ${state.tracksOpen ? `<section class="tracks-panel" id="tracks-panel" aria-label="Озвучка, субтитры и версия">
        <div class="tracks-panel__in card">
          <div class="pop__col"><h2 class="pop__title">${icon("speaker-high")}Озвучка</h2>${AudioList()}</div>
          <div class="pop__col"><h2 class="pop__title">${icon("subtitles")}Субтитры</h2>${SubsList()}</div>
          <div class="pop__col"><h2 class="pop__title">${icon("film-strip")}Версия видео</h2>${VersionList()}
            <p class="pop__note">${icon("bookmark-simple")}Выбор запоминается для всего сериала и подставляется в каждую серию</p></div>
        </div>
      </section>` : ""}

      <div class="title__grid">
        <div class="title__main">
          <section class="block block--episodes" aria-labelledby="eps-h">
            <header class="block__head"><h2 class="block__title" id="eps-h">Серии</h2>
              <div class="seg" role="tablist" aria-label="Сезон">${seasons.map((s) => `<button class="seg__item${s.n === state.season ? " is-selected" : ""}" type="button" role="tab" aria-selected="${s.n === state.season}" data-action="season" data-n="${s.n}">${s.label}</button>`).join("")}</div>
            </header>
            <p class="block__note">${state.season === 2 ? `Просмотрено ${watched} из 12 · озвучка Jaskier для 11–12 серий ещё не вышла` : "Сезон просмотрен полностью"}</p>
            <div class="episodes">${eps.map((x) => EpisodeRow(x)).join("")}</div>
          </section>

          <section class="block" aria-labelledby="sim-h">
            <header class="block__head"><h2 class="block__title" id="sim-h">Похожее</h2><p class="block__note block__note--inline">Тихая мистика, ночные города, Studio Kawara</p></header>
            <div class="row row--posters row--flush scroll-x" data-row>${["kodama-forest", "bridge-aoi", "ring-of-light", "hotel-midnight", "fog-river", "northern-light"].map((id) => Poster(D.byId[id])).join("")}</div>
          </section>

          <section class="block" aria-labelledby="cast-h">
            <header class="block__head"><h2 class="block__title" id="cast-h">Актёры и создатели</h2></header>
            <div class="cast scroll-x">${S.cast.map((c) => `<div class="person"><span class="person__img"><img src="${D.img(c.img, 240, 240)}" alt="" loading="lazy" decoding="async"></span><b>${esc(c.actor)}</b><span>${esc(c.character)}</span></div>`).join("")}${S.staff.map((p) => `<div class="person"><span class="person__img person__img--mono" aria-hidden="true">${esc(p.name.split(" ").map((w) => w[0]).join("").slice(0, 2))}</span><b>${esc(p.name)}</b><span>${esc(p.role)}</span></div>`).join("")}</div>
          </section>

          <section class="block" aria-labelledby="info-h">
            <header class="block__head"><h2 class="block__title" id="info-h">Подробная информация</h2></header>
            <dl class="credits">
              <div><dt>Оригинальное название</dt><dd>${esc(t.original)} · <span lang="ja">${esc(t.native)}</span></dd></div>
              <div><dt>Студия</dt><dd>${esc(t.studio)}</dd></div>
              <div><dt>Год и страна</dt><dd>${t.year} · ${esc(t.country)}</dd></div>
              <div><dt>Жанры</dt><dd>${esc(t.genres.join(", "))}</dd></div>
              <div><dt>Возраст</dt><dd>${esc(t.age)}</dd></div>
              <div><dt>Озвучка</dt><dd>${S.audio.map((a) => `${esc(a.studio)} — ${esc(a.codec)} ${esc(a.channels)}`).join("<br>")}</dd></div>
              <div><dt>Субтитры</dt><dd>${S.subtitles.filter((s) => s.format).map((s) => `${esc(s.lang)} · ${esc(s.label)} (${esc(s.format)})`).join("<br>")}</dd></div>
              <div><dt>Версии видео</dt><dd>${S.versions.map((v) => `${esc(v.label)} — ${esc(v.codec)}, ${esc(v.size)}`).join("<br>")}</dd></div>
            </dl>
          </section>
        </div>

        <aside class="title__side">
          <section class="card" aria-labelledby="order-h">
            <header class="block__head"><h2 class="block__title block__title--sm" id="order-h">Порядок просмотра</h2>
              <div class="seg seg--sm" role="tablist" aria-label="Порядок">
                <button class="seg__item${state.order === "release" ? " is-selected" : ""}" type="button" role="tab" aria-selected="${state.order === "release"}" data-action="order" data-v="release">По выходу</button>
                <button class="seg__item${state.order === "chrono" ? " is-selected" : ""}" type="button" role="tab" aria-selected="${state.order === "chrono"}" data-action="order" data-v="chrono">По хронологии</button>
              </div></header>
            ${FranchiseOrder()}
          </section>
        </aside>
      </div>
    </div>`;
  }

  // ---------- Плеер ----------

  // Пропуск (Netflix/Prime): крупная кнопка справа над таймлайном. Сама прячется через 7 с после начала
  // отрезка и возвращается вместе с управлением. В титрах вместо неё — «Следующая серия» с отсчётом.
  const COUNTDOWN = 10;
  function SkipSlot() {
    const m = activeMarker();
    if (!m) return "";
    const next = S.episodes.find((x) => x.n === state.episode + 1);
    if (m.type === "ending" || m.type === "preview") {
      if (!next || state.creditsDismissed) return "";
      const left = Math.max(0, Math.ceil(m.type === "ending" ? m.start + COUNTDOWN - state.pos : 0));
      return `<div class="nextup" role="group" aria-label="Следующая серия">
        <span class="nextup__art"><img src="${D.img(next.img, 320, 180)}" alt=""><span class="nextup__ring" style="--p:${(1 - left / COUNTDOWN).toFixed(3)}"></span></span>
        <span class="nextup__text"><span class="nextup__eyebrow">Следующая серия${state.playing ? ` через <b id="nextup-left">${left}</b> с` : ""}</span><b>${next.n}. ${esc(next.title)}</b></span>
        <span class="nextup__btns">
          <button class="btn btn--primary" type="button" data-action="next">${icon("play", { fill: true })}<span>Смотреть</span></button>
          <button class="btn btn--secondary" type="button" data-action="credits">Смотреть титры</button>
        </span>
      </div>`;
    }
    const label = { recap: "Пропустить пересказ", opening: "Пропустить опенинг" }[m.type];
    return `<button class="skip" type="button" data-action="skip" data-start="${m.start}" style="--left:${(Math.max(0, m.end - state.pos) / (m.end - m.start)).toFixed(3)}">${GLYPH}<span>${label}</span></button>`;
  }
  const skipQuiet = () => {
    const m = activeMarker();
    return m && (m.type === "recap" || m.type === "opening") && state.pos - m.start >= 7 && !state.controls && state.playing && !isPhone();
  };

  // Кадры для превью над таймлайном: по одному на каждые 10 % серии
  const THUMBS = [117, 1018, 1015, 1036, 1039, 1043, 1044, 1047, 1050, 1057];
  const thumbAt = (sec) => D.img(THUMBS[Math.min(THUMBS.length - 1, Math.floor((sec / duration()) * THUMBS.length))], 320, 180);

  function Timeline() {
    const d = duration();
    return `<div class="timeline" id="timeline" role="slider" tabindex="0" aria-label="Позиция" aria-valuemin="0" aria-valuemax="${d}" aria-valuenow="${Math.round(state.pos)}" aria-valuetext="${time(state.pos)} из ${time(d)}">
      <div class="timeline__preview" id="tl-preview" aria-hidden="true"><img alt="" src="${thumbAt(state.pos)}"><span></span></div>
      <div class="timeline__track">
        ${markers().map((m) => `<span class="timeline__mark timeline__mark--${m.type}" style="left:${(m.start / d) * 100}%;width:${((m.end - m.start) / d) * 100}%" title="${esc(m.label)} · ${time(m.start)}–${time(m.end)}"></span>`).join("")}
        <span class="timeline__fill" style="width:${(state.pos / d) * 100}%"></span>
        <span class="timeline__head" style="left:${(state.pos / d) * 100}%"></span>
      </div>
    </div>`;
  }

  // Звук и субтитры — одна панель в две колонки (Netflix)
  function TracksPop() {
    return `<div class="pop pop--tracks" role="dialog" aria-label="Звук и субтитры"><button class="pop__done" type="button" data-action="close-pop">Готово</button>
      <div class="pop__col"><h3 class="pop__title">${icon("speaker-high")}Озвучка</h3>${AudioList({ compact: true })}
        <p class="pop__note">${icon("timer")}Сдвиг StudioBand с этой версией видео: +120 мс — подобран при первом запуске</p></div>
      <div class="pop__col"><h3 class="pop__title">${icon("subtitles")}Субтитры</h3>${SubsList()}</div>
    </div>`;
  }
  function VersionPop() {
    return `<div class="pop pop--version" role="dialog" aria-label="Версия видео"><button class="pop__done" type="button" data-action="close-pop">Готово</button><div class="pop__col"><h3 class="pop__title">${icon("film-strip")}Версия видео</h3>${VersionList()}
      <p class="pop__note">${icon("lightning")}Воспроизведение напрямую, без перекодирования</p></div></div>`;
  }
  const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2];
  const speedLabel = (x) => `${String(x).replace(".", ",")}×`;
  function SpeedPop() {
    return `<div class="pop pop--speed" role="dialog" aria-label="Скорость"><button class="pop__done" type="button" data-action="close-pop">Готово</button><div class="pop__col"><h3 class="pop__title">${icon("gauge")}Скорость</h3>
      <div class="choice" role="radiogroup" aria-label="Скорость">${SPEEDS.map((x) => `<button class="choice__item${x === state.speed ? " is-selected" : ""}" type="button" role="radio" aria-checked="${x === state.speed}" data-action="speed" data-v="${x}"><span class="choice__radio"></span><span class="choice__text"><b>${speedLabel(x)}${x === 1 ? " · обычная" : ""}</b></span></button>`).join("")}</div></div></div>`;
  }
  // Серии прямо в плеере (Netflix)
  function EpisodesPop() {
    return `<div class="pop pop--episodes" role="dialog" aria-label="Серии"><button class="pop__done" type="button" data-action="close-pop">Готово</button><div class="pop__col"><h3 class="pop__title">${icon("stack")}2 сезон · 12 серий</h3>
      <div class="episodes episodes--pop">${S.episodes.map((x) => EpisodeRow(x, { compact: true })).join("")}</div></div></div>`;
  }

  function PlayerPage() {
    const e = ep();
    const a = audioOf(), s = subsOf(), v = versionOf();
    const next = S.episodes.find((x) => x.n === e.n + 1);
    const pops = { tracks: TracksPop, version: VersionPop, speed: SpeedPop, episodes: EpisodesPop };
    return `<div class="player${state.playing ? " is-playing" : ""}${state.controls || !state.playing || state.pop ? " show-controls" : ""}" id="player">
      <div class="player__room">
        <div class="player__screen" id="screen">
          <img class="player__frame${state.playing ? "" : " is-paused"}" src="${D.img(e.img, 1920, 1080)}" alt="" decoding="async">
          <span class="bars bars--top"></span><span class="bars bars--bottom"></span>
          ${s.id !== "off" ? `<p class="subline">${s.id === "signs" ? `<span class="subline__sign">Станция Сайто · 終電 23:58</span>` : "— Ты тоже его видишь? Последний вагон пустой."}</p>` : ""}
          <button class="player__center" type="button" data-action="toggle" aria-label="${state.playing ? "Пауза" : "Смотреть"}">${icon(state.playing ? "pause" : "play", { fill: true })}</button>
        </div>
      </div>

      ${state.playing ? "" : `<div class="pause-info" aria-live="polite">
        <p class="pause-info__eyebrow">Вы смотрите</p>
        <h2 class="pause-info__title">${esc(saito.title)}</h2>
        <p class="pause-info__ep">${S.season} сезон · ${e.n} серия · «${esc(e.title)}»</p>
        <p class="pause-info__desc">${esc(SYNOPSIS[e.n])}</p>
      </div>`}

      <header class="player__top">
        <a class="icon-btn icon-btn--lg" href="#title" aria-label="Назад к «Станции Сайто»">${icon("arrow-left")}</a>
        <div class="player__name"><b>${esc(saito.title)}</b><span>${S.season} сезон · ${e.n} серия · ${esc(e.title)}</span></div>
        <div class="player__top-right">
          <button class="chip-btn" type="button" data-action="pop" data-pop="version" aria-label="Версия видео: ${esc(v.label)}">${icon("film-strip")}<span>${esc(v.label)}</span></button>
        </div>
      </header>

      <div class="player__skip${skipQuiet() ? " is-quiet" : ""}" id="skip">${SkipSlot()}</div>

      <footer class="player__bottom">
        ${Timeline()}
        <div class="controls">
          <div class="controls__left">
            ${IconBtn(state.playing ? "pause" : "play", state.playing ? "Пауза (пробел)" : "Смотреть (пробел)", { size: "lg", fill: true, cls: "icon-btn--play", attrs: ' data-action="toggle"' })}
            ${IconBtn("arrow-counter-clockwise", "Назад на 10 с (←)", { attrs: ' data-action="seek" data-d="-10"' })}
            ${IconBtn("arrow-clockwise", "Вперёд на 10 с (→)", { attrs: ' data-action="seek" data-d="10"' })}
            <div class="volume">${IconBtn(state.volume ? "speaker-high" : "speaker-x", "Звук", { attrs: ' data-action="mute"' })}<input type="range" min="0" max="1" step="0.01" value="${state.volume}" aria-label="Громкость" data-action="volume" style="--v:${state.volume * 100}%"></div>
            <span class="time"><span id="t-pos">${time(state.pos)}</span><span class="time__sep">/</span>${time(duration())}</span>
          </div>
          <div class="controls__right">
            <button class="chip-btn chip-btn--icon${state.pop === "episodes" ? " is-open" : ""}" type="button" data-action="pop" data-pop="episodes" aria-expanded="${state.pop === "episodes"}">${icon("stack")}<span>Серии</span></button>
            <button class="chip-btn chip-btn--tracks${state.pop === "tracks" ? " is-open" : ""}" type="button" data-action="pop" data-pop="tracks" aria-expanded="${state.pop === "tracks"}" aria-label="Звук и субтитры: ${esc(a.studio)}, ${esc(s.label)}">${icon("speaker-high")}<span><b>${esc(a.studio)}</b> · ${esc(a.channels)}</span><span class="chip-btn__sep"></span>${icon("subtitles")}<span>${s.id === "off" ? "Выкл." : esc(s.label)}</span></button>
            <button class="chip-btn chip-btn--speed${state.pop === "speed" ? " is-open" : ""}" type="button" data-action="pop" data-pop="speed" aria-expanded="${state.pop === "speed"}" aria-label="Скорость: ${speedLabel(state.speed)}">${icon("gauge")}<span>${speedLabel(state.speed)}</span></button>
            ${next ? `<button class="chip-btn chip-btn--next" type="button" data-action="next" aria-label="Следующая: ${next.n} серия"><span class="chip-btn__art"><img src="${D.img(next.img, 160, 90)}" alt=""></span><span>${next.n} серия</span>${icon("skip-forward", { fill: true })}</button>` : ""}
            ${IconBtn("picture-in-picture", "Картинка в картинке", { attrs: ' data-soon="Картинка в картинке"' })}
            ${IconBtn("corners-out", "Во весь экран", { attrs: ' data-action="fullscreen"' })}
          </div>
        </div>
      </footer>
      ${state.pop ? `<div class="scrim" data-action="close-pop" aria-hidden="true"></div>${pops[state.pop]()}` : ""}

      <section class="player__below" aria-label="О серии">
        <div class="player__info">
          <p class="eyebrow">${icon("sparkle", { fill: true })}${S.season} сезон · ${e.n} серия · ${e.runtime} мин</p>
          <h1 class="player__h">${esc(e.title)}</h1>
          <p class="player__desc">${esc(SYNOPSIS[e.n])}</p>
        </div>
        <div class="player__next">
          <h2 class="block__title block__title--sm">Дальше в сезоне</h2>
          <div class="episodes episodes--compact">${S.episodes.filter((x) => x.n > e.n).slice(0, 3).map((x) => EpisodeRow(x, { compact: true })).join("")}</div>
        </div>
      </section>
    </div>`;
  }

  // ---------- Меню карточки: «⋯», долгое нажатие, правая кнопка ----------

  function openMenu(kind, id, anchor) {
    const t = D.byId[id];
    const items = kind === "resume"
      ? [["play", "Продолжить", "m-play"], ["info", "О тайтле", "m-info"], ["check-circle", "Отметить просмотренным", "m-watched"], ["x-circle", "Убрать из «Продолжить просмотр»", "m-hide"]]
      : [["play", "Смотреть", "m-play"], [state.list.has(id) ? "check" : "plus", state.list.has(id) ? "Убрать из списка" : "В список", "quick-list"], ["thumbs-up", state.liked.has(id) ? "Снять «Нравится»" : "Нравится", "quick-like"], ["info", "О тайтле", "m-info"]];
    const layer = document.getElementById("layer");
    const phone = isPhone();
    layer.innerHTML = `<div class="menu-scrim" data-action="menu-close"></div>
      <div class="menu${phone ? " menu--sheet" : ""}" role="menu" aria-label="${esc(t.title)}">
        ${phone ? `<div class="menu__head"><img src="${t.thumb || t.poster}" alt=""><span><b>${esc(t.title)}</b><span>${kindLabel[t.kind]} · ${t.year} · ★ ${rating(t)}</span></span></div>` : ""}
        ${items.map(([ic, label, act]) => `<button class="menu__item" type="button" role="menuitem" data-action="${act}" data-id="${id}">${icon(ic)}<span>${esc(label)}</span></button>`).join("")}
        ${phone ? `<button class="menu__item menu__item--cancel" type="button" data-action="menu-close">Отмена</button>` : ""}
      </div>`;
    const menu = layer.querySelector(".menu");
    if (!phone && anchor) {
      const r = anchor.getBoundingClientRect();
      const w = 280, h = menu.offsetHeight;
      menu.style.left = `${Math.min(window.innerWidth - w - 12, Math.max(12, r.right - w))}px`;
      menu.style.top = `${r.bottom + 6 + h > window.innerHeight ? r.top - h - 6 : r.bottom + 6}px`;
    }
    state.menu = { kind, id, anchor };
    menu.querySelector(".menu__item")?.focus({ preventScroll: true });
  }
  function closeMenu() {
    const layer = document.getElementById("layer");
    if (layer) layer.innerHTML = "";
    state.menu?.anchor?.focus?.({ preventScroll: true });
    state.menu = null;
  }

  // ---------- Отрисовка ----------

  const pages = { home: HomePage, title: TitlePage, player: PlayerPage };
  const frameOf = { home: () => D.byId[D.spotlight.id].backdrop, title: () => saito.backdrop, player: () => D.img(ep().img, 1920, 1080) };

  function render() {
    document.documentElement.dataset.route = state.route;
    // Сохранить прокрутку полок между перерисовками
    const keep = [...document.querySelectorAll("[data-row]")].map((r) => r.scrollLeft);
    document.getElementById("root").innerHTML = Shell(pages[state.route]());
    document.querySelectorAll("[data-row]").forEach((r, i) => { if (keep[i]) r.scrollLeft = keep[i]; });
    setAmbient(frameOf[state.route]());
    bindRows();
    if (state.route === "player") startTick(); else stopTick();
    onScroll();
  }

  // Только то, что меняется каждую секунду, — без полной перерисовки
  function updatePlayer() {
    if (state.route !== "player") return;
    const d = duration();
    const fill = document.querySelector(".timeline__fill"), head = document.querySelector(".timeline__head");
    if (fill) fill.style.width = `${(state.pos / d) * 100}%`;
    if (head) head.style.left = `${(state.pos / d) * 100}%`;
    const tl = document.getElementById("timeline");
    if (tl) { tl.setAttribute("aria-valuenow", Math.round(state.pos)); tl.setAttribute("aria-valuetext", `${time(state.pos)} из ${time(d)}`); }
    const tp = document.getElementById("t-pos");
    if (tp) tp.textContent = time(state.pos);
    const sk = document.getElementById("skip");
    if (sk) {
      const html = SkipSlot();
      if (sk.dataset.html !== html) {
        // Не перерисовывать отсчёт целиком, если поменялись только цифры: фокус на кнопках сохраняется
        const kind = (h) => h.replace(/<b id="nextup-left">\d+<\/b>|--p:[\d.]+|--left:[\d.]+/g, "");
        if (sk.dataset.html && kind(sk.dataset.html) === kind(html) && sk.firstElementChild) {
          const m = activeMarker();
          const nl = document.getElementById("nextup-left");
          if (nl && m) { const left = Math.max(0, Math.ceil(m.start + COUNTDOWN - state.pos)); nl.textContent = left; sk.querySelector(".nextup__ring")?.style.setProperty("--p", (1 - left / COUNTDOWN).toFixed(3)); }
          const b = sk.querySelector(".skip"); if (b && m) b.style.setProperty("--left", (Math.max(0, m.end - state.pos) / (m.end - m.start)).toFixed(3));
        } else sk.innerHTML = html;
        sk.dataset.html = html;
      }
      sk.classList.toggle("is-quiet", !!skipQuiet());
    }
  }

  function startTick() {
    stopTick();
    tickTimer = setInterval(() => {
      if (!state.playing) return;
      state.pos = Math.min(duration(), state.pos + state.speed);
      const m = activeMarker();
      // Обратный отсчёт в титрах дошёл до нуля — следующая серия
      if (m?.type === "ending" && !state.creditsDismissed && state.pos >= m.start + COUNTDOWN && S.episodes.some((x) => x.n === state.episode + 1)) { nextEpisode(); return; }
      if (state.pos >= duration()) { state.playing = false; render(); return; }
      updatePlayer();
    }, 1000);
    wakeControls();
  }
  function stopTick() { clearInterval(tickTimer); clearTimeout(controlsTimer); }

  // Управление и курсор прячутся через 3 с без движения; на паузе и с открытой панелью — видно
  function wakeControls() {
    state.controls = true;
    document.getElementById("player")?.classList.add("show-controls");
    document.getElementById("skip")?.classList.remove("is-quiet");
    clearTimeout(controlsTimer);
    controlsTimer = setTimeout(() => {
      state.controls = false;
      if (state.playing && !state.pop && !isPhone()) document.getElementById("player")?.classList.remove("show-controls");
      updatePlayer();
    }, 3000);
  }

  function seek(to) {
    state.pos = Math.max(0, Math.min(duration() - 1, to));
    const m = activeMarker();
    if (!m || m.type !== "ending") state.creditsDismissed = false;
    updatePlayer();
    wakeControls();
  }

  // Проход луча при смене экрана
  function sweep() {
    if (reduced()) return;
    const b = document.getElementById("beam");
    b.classList.remove("is-on");
    void b.offsetWidth;
    b.classList.add("is-on");
  }

  function toast(text, o = {}) {
    const box = document.getElementById("toasts");
    const el = document.createElement("div");
    el.className = "toast";
    el.innerHTML = `${icon(o.icon || "info")}<span>${esc(text)}</span>`;
    box.append(el);
    setTimeout(() => el.classList.add("is-out"), 2600);
    setTimeout(() => el.remove(), 3000);
  }

  // Стрелки полок: показывать только когда есть куда листать
  function bindRows() {
    document.querySelectorAll("[data-row]").forEach((row) => {
      const nav = row.parentElement.querySelector(".shelf__nav");
      if (!nav) return;
      const [l, r] = nav.querySelectorAll("button");
      const upd = () => {
        l.disabled = row.scrollLeft < 4;
        r.disabled = row.scrollLeft + row.clientWidth > row.scrollWidth - 4;
      };
      row.addEventListener("scroll", upd, { passive: true });
      upd();
    });
  }

  function onScroll() {
    const tb = document.getElementById("topbar");
    const y = window.scrollY;
    if (tb) tb.classList.toggle("is-solid", y > 40);
    document.querySelector(".ios-status")?.classList.toggle("is-solid", y > 20);
  }

  // ---------- События ----------

  function route() {
    const r = location.hash.slice(1);
    const next = routes.includes(r) ? r : "home";
    const changed = next !== state.route;
    state.route = next;
    state.pop = null;
    closeMenu();
    if (next === "player") { state.playing = true; }
    render();
    if (changed) { window.scrollTo(0, 0); sweep(); }
  }

  function toggleList(id) {
    state.list.has(id) ? state.list.delete(id) : state.list.add(id);
    const on = state.list.has(id);
    document.querySelectorAll(`[data-action="quick-list"][data-id="${id}"]`).forEach((b) => {
      b.setAttribute("aria-pressed", on);
      const i = b.querySelector("i"); if (i) i.className = `ph ph-${on ? "check" : "plus"}`;
      const s = b.querySelector("span"); if (s && b.classList.contains("act")) s.textContent = on ? "В списке" : "В список";
      if (!b.classList.contains("act")) { b.setAttribute("aria-label", on ? "Убрать из списка" : "В список"); b.title = b.getAttribute("aria-label"); }
    });
    toast(on ? `«${D.byId[id].title}» — в «Моём списке»` : `«${D.byId[id].title}» убран из списка`, { icon: on ? "check" : "minus" });
  }
  function toggleLike(id) {
    state.liked.has(id) ? state.liked.delete(id) : state.liked.add(id);
    const on = state.liked.has(id);
    document.querySelectorAll(`[data-action="quick-like"][data-id="${id}"]`).forEach((b) => {
      b.setAttribute("aria-pressed", on);
      const i = b.querySelector("i"); if (i) i.className = `${on ? "ph-fill" : "ph"} ph-thumbs-up`;
      const s = b.querySelector("span"); if (s && b.classList.contains("act")) s.textContent = on ? "Нравится" : "Оценить";
    });
    toast(on ? "Учтём в рекомендациях" : "Оценка снята", { icon: "thumbs-up" });
  }
  function dropResume(id, why) {
    state.hidden.add(id);
    const card = document.querySelector(`.row--resume [data-card="${id}"]`);
    const row = card?.parentElement;
    card?.remove();
    if (row && !row.children.length) row.closest(".shelf")?.remove();
    toast(why === "watched" ? `«${D.byId[id].title}» отмечен просмотренным` : `«${D.byId[id].title}» убран из «Продолжить просмотр»`, { icon: "check" });
  }

  let suppressClick = false;
  document.addEventListener("click", (ev) => {
    if (suppressClick) { suppressClick = false; ev.preventDefault(); ev.stopPropagation(); return; }
    const el0 = ev.target.closest("[data-action]");
    const a0 = el0?.dataset.action;
    // Действия меню
    if (a0 === "menu-close") { closeMenu(); return; }
    if (a0 && a0.startsWith("m-")) {
      const id = el0.dataset.id, kind = state.menu?.kind;
      closeMenu();
      if (a0 === "m-hide") dropResume(id, "hide");
      else if (a0 === "m-watched") dropResume(id, "watched");
      else if (a0 === "m-play") { if (id === "saito") location.hash = kind === "resume" ? "#player" : "#title"; else toast(`Плеер «${D.byId[id].title}» — в следующих макетах`, { icon: "hourglass" }); }
      else if (a0 === "m-info") { if (id === "saito") location.hash = "#title"; else toast(`Страница «${D.byId[id].title}» — в следующих макетах`, { icon: "hourglass" }); }
      return;
    }
    if (a0 === "quick-list") { ev.preventDefault(); if (state.menu) closeMenu(); toggleList(el0.dataset.id); return; }
    if (a0 === "quick-like") { ev.preventDefault(); if (state.menu) closeMenu(); toggleLike(el0.dataset.id); return; }
    if (a0 === "quick-play") { ev.preventDefault(); const id = el0.dataset.id; if (id === "saito") location.hash = "#player"; else toast(`Плеер «${D.byId[id].title}» — в следующих макетах`, { icon: "hourglass" }); return; }
    if (a0 === "menu") { ev.preventDefault(); state.menu?.id === el0.dataset.id ? closeMenu() : openMenu(el0.dataset.kind, el0.dataset.id, el0); return; }
    if (state.menu && !ev.target.closest(".menu")) closeMenu();

    const soon = ev.target.closest("[data-soon]");
    if (soon) { ev.preventDefault(); toast(`${soon.dataset.soon} — в следующих макетах`, { icon: "hourglass" }); return; }
    const epLink = ev.target.closest("[data-episode]");
    if (epLink) {
      const n = Number(epLink.dataset.episode);
      if (state.season !== 2 && state.route === "title") { ev.preventDefault(); toast("Первый сезон просмотрен — пересмотр в следующих макетах", { icon: "check" }); return; }
      if (n !== state.episode) { state.episode = n; state.pos = 0; state.creditsDismissed = false; }
      if (state.route === "player") { ev.preventDefault(); state.playing = true; state.pop = null; render(); window.scrollTo({ top: 0, behavior: reduced() ? "auto" : "smooth" }); }
      return;
    }
    const el = el0;
    if (!el) {
      if (state.pop && !ev.target.closest(".pop")) { state.pop = null; render(); }
      return;
    }
    const a = a0;
    if (a === "toggle") { state.playing = !state.playing; render(); }
    else if (a === "seek") seek(state.pos + Number(el.dataset.d));
    else if (a === "skip") {
      const m = activeMarker();
      if (m) { seek(m.end); toast(m.type === "opening" ? "Опенинг пропущен" : "Пересказ пропущен", { icon: "skip-forward" }); }
    }
    else if (a === "credits") { state.creditsDismissed = true; updatePlayer(); }
    else if (a === "next") nextEpisode();
    else if (a === "close-pop") { state.pop = null; render(); }
    else if (a === "mute") { state.volume = state.volume ? 0 : 0.8; render(); }
    else if (a === "pop") { state.pop = state.pop === el.dataset.pop ? null : el.dataset.pop; render(); }
    else if (a === "audio") { state.audio = el.dataset.id; const t = audioOf(); render(); toast(`Озвучка ${t.studio} — запомнено для всей «Станции Сайто»`, { icon: "speaker-high" }); }
    else if (a === "subs") { state.subs = el.dataset.id; render(); }
    else if (a === "version") { state.version = el.dataset.id; render(); toast(`Версия: ${versionOf().label}`, { icon: "film-strip" }); }
    else if (a === "speed") { state.speed = Number(el.dataset.v); state.pop = null; render(); }
    else if (a === "tracks-open") { state.tracksOpen = !state.tracksOpen; render(); if (state.tracksOpen) document.getElementById("tracks-panel")?.scrollIntoView({ block: "nearest", behavior: reduced() ? "auto" : "smooth" }); }
    else if (a === "season") { state.season = Number(el.dataset.n); render(); }
    else if (a === "order") { state.order = el.dataset.v; render(); }
    else if (a === "fullscreen") { document.fullscreenElement ? document.exitFullscreen() : document.getElementById("player")?.requestFullscreen?.().catch(() => {}); }
    else if (a === "scroll") {
      const row = el.closest(".shelf").querySelector("[data-row]");
      row.scrollBy({ left: Number(el.dataset.dir) * row.clientWidth * 0.85, behavior: reduced() ? "auto" : "smooth" });
    }
  });

  function nextEpisode() {
    const next = S.episodes.find((x) => x.n === state.episode + 1);
    if (!next) return;
    state.episode = next.n; state.pos = 0; state.playing = true; state.pop = null; state.creditsDismissed = false;
    render();
    toast(`${next.n} серия · ${next.title}`, { icon: "skip-forward" });
  }

  document.addEventListener("input", (ev) => {
    if (ev.target.dataset.action === "volume") {
      state.volume = Number(ev.target.value);
      ev.target.style.setProperty("--v", `${state.volume * 100}%`);
    }
  });

  // Долгое нажатие на карточку (телефон) и правая кнопка (компьютер) открывают то же меню, что «⋯»
  let pressTimer = 0, pressAt = null;
  document.addEventListener("pointerdown", (ev) => {
    const card = ev.target.closest("[data-card]");
    if (!card || ev.pointerType !== "touch" || ev.target.closest("button")) return;
    pressAt = [ev.clientX, ev.clientY];
    pressTimer = setTimeout(() => { suppressClick = true; navigator.vibrate?.(8); openMenu(card.dataset.kind, card.dataset.card, null); }, 480);
  });
  document.addEventListener("pointermove", (ev) => { if (pressAt && Math.hypot(ev.clientX - pressAt[0], ev.clientY - pressAt[1]) > 8) { clearTimeout(pressTimer); pressAt = null; } }, { passive: true });
  document.addEventListener("pointerup", () => { clearTimeout(pressTimer); pressAt = null; setTimeout(() => { suppressClick = false; }, 400); });
  document.addEventListener("contextmenu", (ev) => {
    const card = ev.target.closest("[data-card]");
    if (!card) return;
    ev.preventDefault();
    openMenu(card.dataset.kind, card.dataset.card, card.querySelector(".resume__more, .poster__frame"));
  });

  // Перемотка по таймлайну: клик и перетаскивание; над дорожкой — превью кадра
  let dragging = false;
  function previewAt(ev) {
    const tl = document.getElementById("timeline"), pv = document.getElementById("tl-preview");
    if (!tl || !pv) return;
    const r = tl.querySelector(".timeline__track").getBoundingClientRect();
    const k = Math.max(0, Math.min(1, (ev.clientX - r.left) / r.width));
    const sec = k * duration();
    const half = pv.offsetWidth / 2;
    pv.style.left = `${Math.max(half, Math.min(r.width - half, k * r.width))}px`;
    const src = thumbAt(sec), img = pv.querySelector("img");
    if (img.getAttribute("src") !== src) img.src = src;
    const m = markers().find((x) => sec >= x.start && sec < x.end && x.type !== "preview");
    pv.querySelector("span").textContent = `${time(sec)}${m ? " · " + m.label : ""}`;
    pv.classList.add("is-on");
  }
  document.addEventListener("pointerdown", (ev) => {
    const tl = ev.target.closest("#timeline");
    if (!tl) return;
    const track = tl.querySelector(".timeline__track");
    dragging = true;
    const go = (e) => {
      const r = track.getBoundingClientRect();
      seek(((e.clientX - r.left) / r.width) * duration());
      previewAt(e);
    };
    go(ev);
    const move = (e) => go(e);
    const up = () => { dragging = false; removeEventListener("pointermove", move); removeEventListener("pointerup", up); if (ev.pointerType === "touch") document.getElementById("tl-preview")?.classList.remove("is-on"); };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  });
  document.addEventListener("pointerover", (ev) => { if (ev.pointerType === "mouse" && ev.target.closest("#timeline")) previewAt(ev); });
  document.addEventListener("pointermove", (ev) => {
    if (state.route !== "player") return;
    wakeControls();
    if (ev.pointerType === "mouse") {
      if (ev.target.closest("#timeline")) previewAt(ev);
      else if (!dragging) document.getElementById("tl-preview")?.classList.remove("is-on");
    }
  }, { passive: true });

  document.addEventListener("keydown", (ev) => {
    if (ev.target.matches("input[type=search], input[type=text]")) { if (ev.key === "Escape") ev.target.blur(); return; }
    if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "k") { ev.preventDefault(); document.querySelector(".search input")?.focus(); return; }
    if (ev.key === "Escape" && state.menu) { closeMenu(); return; }
    if (ev.key === "Escape" && state.pop) { state.pop = null; render(); return; }
    if (state.route !== "player") return;
    if (ev.target.closest(".pop, .menu") && (ev.key === " " || ev.key === "Enter")) return;
    if (ev.key === " " || ev.key === "k") { ev.preventDefault(); state.playing = !state.playing; render(); }
    else if (ev.key === "ArrowLeft") { ev.preventDefault(); seek(state.pos - 10); }
    else if (ev.key === "ArrowRight") { ev.preventDefault(); seek(state.pos + 10); }
    else if (ev.key.toLowerCase() === "s") document.querySelector("[data-action=skip]")?.click();
    else if (ev.key.toLowerCase() === "n") nextEpisode();
    else wakeControls();
  });

  window.addEventListener("scroll", onScroll, { passive: true });
  window.addEventListener("hashchange", route);
  let lastPhone = isPhone();
  window.addEventListener("resize", () => { closeMenu(); if (isPhone() !== lastPhone) { lastPhone = isPhone(); render(); } });

  if (!document.getElementById("layer")) { const l = document.createElement("div"); l.id = "layer"; document.body.append(l); }
  route();
  window.Cinema = { state, render, seek, openMenu };
})();

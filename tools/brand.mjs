// Фирменные файлы DalyCinema из одного описания знака «Проектор».
//   bun tools/brand.mjs   (или node tools/brand.mjs)
// Пишет SVG и PNG в design/brand/. PNG рисует установленный Google Chrome без окна.
import { mkdirSync, writeFileSync, rmSync, mkdtempSync } from "node:fs";
import { join, resolve } from "node:path";
import { tmpdir } from "node:os";
import { execFileSync } from "node:child_process";

const BRAND = "design/brand";
const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";

// Знак: слева экран, в середине луч (он же «плей»), справа объектив. Поле 100×100.
const glyph = (c) => `<g fill="${c}" stroke="${c}" stroke-linecap="round" stroke-linejoin="round">
    <path d="M19 25V75" fill="none" stroke-width="10.5"/>
    <path d="M35 31V69L66 50Z" stroke-width="8"/>
    <circle cx="82" cy="50" r="7.5" stroke="none"/>
  </g>`;
// Цвет «Янтарь»: один тон без перехода между оттенками
const AMBER = { base: "#EE8E16", hi: "#FFC572", lo: "#A9540A", glow: "#F7A43A", dark: "#100D0A" };

// Суперэллипс — форма иконок iOS и macOS, как у DalyWave
function squircle(x, y, size, n = 5, steps = 240) {
  const a = size / 2;
  let d = "";
  for (let i = 0; i <= steps; i++) {
    const t = (2 * Math.PI * i) / steps;
    const c = Math.cos(t), s = Math.sin(t);
    d += (i ? "L" : "M") + (x + a + a * Math.sign(c) * Math.abs(c) ** (2 / n)).toFixed(2) + " " + (y + a + a * Math.sign(s) * Math.abs(s) ** (2 / n)).toFixed(2);
  }
  return d + "Z";
}
// Знак внутри поля: 68 % от меньшей стороны, по центру
const glyphIn = (x, y, w, h, color = "#fff", k = 0.68) =>
  `<g transform="translate(${x + w / 2} ${y + h / 2}) scale(${(Math.min(w, h) / 100) * k}) translate(-50 -50)">${glyph(color)}</g>`;
const svg = (w, h, body) => `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">${body}</svg>\n`;

// Поле: «flat» — плоский янтарь (основная иконка), «light» — тот же тон светлее в углу (альтернативная)
const field = (id, x, y, w, h, finish) => finish === "flat"
  ? { defs: "", fill: AMBER.base }
  : {
      defs: `<radialGradient id="${id}" cx="${x + w * 0.2}" cy="${y + h * 0.08}" r="${Math.max(w, h) * 1.12}" gradientUnits="userSpaceOnUse">
        <stop offset="0" stop-color="${AMBER.hi}"/><stop offset=".46" stop-color="${AMBER.base}"/><stop offset="1" stop-color="${AMBER.lo}"/></radialGradient>`,
      fill: `url(#${id})`,
    };

const files = {
  // Сам знак, цвет — currentColor: для боковой панели, кнопок, заставки
  "glyph.svg": svg(100, 100, glyph("currentColor")),
};
const renders = [];

for (const [finish, suffix] of [["flat", ""], ["light", "-light"]]) {
  const sq = field("s-g", 0, 0, 1024, 1024, finish);
  // Квадрат во весь кадр: iOS сама накладывает маску
  files[`icon-square${suffix}.svg`] = svg(1024, 1024, `<defs>${sq.defs}</defs><rect width="1024" height="1024" fill="${sq.fill}"/>${glyphIn(0, 0, 1024, 1024)}`);
  // Суперэллипс с прозрачными углами: фавикон, сайт, README
  const r = field("r-g", 0, 0, 1024, 1024, finish);
  files[`icon-rounded${suffix}.svg`] = svg(1024, 1024, `<defs>${r.defs}<clipPath id="r-c"><path d="${squircle(0, 0, 1024)}"/></clipPath></defs>
    <g clip-path="url(#r-c)"><rect width="1024" height="1024" fill="${r.fill}"/></g>${glyphIn(0, 0, 1024, 1024)}`);
  // macOS: тело 824 по сетке Apple, поля и мягкая тень
  const m = field("m-g", 100, 100, 824, 824, finish);
  files[`icon-macos${suffix}.svg`] = svg(1024, 1024, `<defs>${m.defs}
      <clipPath id="m-c"><path d="${squircle(100, 100, 824)}"/></clipPath>
      <filter id="m-s" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" dy="12" stdDeviation="14" flood-color="#000" flood-opacity=".32"/></filter>
    </defs>
    <path d="${squircle(100, 100, 824)}" fill="${AMBER.base}" filter="url(#m-s)"/>
    <g clip-path="url(#m-c)"><rect x="100" y="100" width="824" height="824" fill="${m.fill}"/></g>${glyphIn(100, 100, 824, 824)}`);
  // Apple TV: 1280×768 для App Store; система скругляет углы и даёт параллакс из слоёв (tv/)
  const t = field("t-g", 0, 0, 1280, 768, finish);
  files[`icon-tvos${suffix}.svg`] = svg(1280, 768, `<defs>${t.defs}</defs><rect width="1280" height="768" fill="${t.fill}"/>${glyphIn(0, 0, 1280, 768, "#fff", 0.5)}`);
  renders.push(
    [`icon-square${suffix}.svg`, 1024, 1024, `icon-1024${suffix}.png`],
    [`icon-macos${suffix}.svg`, 1024, 1024, `icon-macos-1024${suffix}.png`],
    [`icon-rounded${suffix}.svg`, 512, 512, `icon-rounded-512${suffix}.png`],
    [`icon-tvos${suffix}.svg`, 1280, 768, `icon-tvos-1280${suffix}.png`],
  );
}

// Темы значка iOS и macOS (26+): светлая — обычная иконка; тёмная — янтарный знак на тёмном;
// монохромная — белый знак без фона, система тонирует его сама; прозрачную система собирает из слоёв.
files["icon-dark.svg"] = svg(1024, 1024, `<defs><linearGradient id="d-bg" x1="0" y1="0" x2="0" y2="1024" gradientUnits="userSpaceOnUse">
    <stop offset="0" stop-color="#26221E"/><stop offset="1" stop-color="${AMBER.dark}"/></linearGradient></defs>
  <rect width="1024" height="1024" fill="url(#d-bg)"/>${glyphIn(0, 0, 1024, 1024, AMBER.glow)}`);
// Слоты каталога ресурсов Xcode: тёмная — без фона (его даёт система), монохромная — без фона
files["icon-ios-dark.svg"] = svg(1024, 1024, glyphIn(0, 0, 1024, 1024, AMBER.glow));
files["icon-ios-tinted.svg"] = svg(1024, 1024, glyphIn(0, 0, 1024, 1024, "#fff"));
// Слои для Icon Composer (iOS, macOS) и для параллакса Apple TV
files["layers/background.svg"] = svg(1024, 1024, `<rect width="1024" height="1024" fill="${AMBER.base}"/>`);
files["layers/glyph.svg"] = svg(1024, 1024, glyphIn(0, 0, 1024, 1024, "#fff"));
files["tv/back.svg"] = svg(1280, 768, `<rect width="1280" height="768" fill="${AMBER.base}"/>`);
files["tv/front.svg"] = svg(1280, 768, glyphIn(0, 0, 1280, 768, "#fff", 0.5));
renders.push(
  ["icon-dark.svg", 1024, 1024, "icon-1024-dark.png"],
  ["icon-ios-dark.svg", 1024, 1024, "icon-ios-dark-1024.png"],
  ["icon-ios-tinted.svg", 1024, 1024, "icon-ios-tinted-1024.png"],
  ["icon-rounded.svg", 180, 180, "apple-touch-icon.png"],
  ["icon-rounded.svg", 32, 32, "favicon-32.png"],
);

mkdirSync(join(BRAND, "layers"), { recursive: true });
mkdirSync(join(BRAND, "tv"), { recursive: true });
for (const [name, content] of Object.entries(files)) writeFileSync(join(BRAND, name), content);
writeFileSync(join(BRAND, "favicon.svg"), files["icon-rounded.svg"]);

// PNG: Chrome без окна снимает страницу с одним SVG на прозрачном фоне
const tmp = mkdtempSync(join(tmpdir(), "dalycinema-brand-"));
try {
  for (const [src, w, h, out] of renders) {
    const body = files[src].replace(/width="\d+" height="\d+"/, `width="${w}" height="${h}"`);
    const page = join(tmp, "page.html");
    writeFileSync(page, `<!doctype html><html><body style="margin:0;background:transparent">${body}</body></html>`);
    execFileSync(CHROME, [
      "--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
      "--default-background-color=00000000", `--window-size=${w},${h}`,
      `--screenshot=${resolve(BRAND, out)}`, `file://${page}`,
    ], { stdio: "ignore" });
    console.log(join(BRAND, out));
  }
} finally {
  rmSync(tmp, { recursive: true, force: true });
}

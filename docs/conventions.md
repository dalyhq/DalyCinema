# Conventions

English · [Русский](conventions.ru.md) · [Українська](conventions.uk.md)

- Names in code are in English; comments are in Russian and short: they say why, not what.
- Secrets live only in `.env` (mode 600). Never in code, logs or API responses.
- Development ports: web 3500, API 8500, Postgres 5500, design mockups 4610; the separate torrent engine, if you need it, 8600.
- Environment variables start with `DALYCINEMA_`.

## Rust

- Edition 2024, `cargo fmt`, `cargo clippy --all-targets -- -D warnings` without warnings.
- Handler errors are `AppError`/`AppResult`. No `unwrap`, `expect` or `panic!` in handlers.
- Migrations are in `crates/server/migrations`, forward only, applied at startup.
- Keys are `uuid DEFAULT uuidv7()`, times are `timestamptz`, foreign keys have an explicit `ON DELETE`.

## API

- Everything is under `/api`: JSON in camelCase, time in RFC 3339 UTC, durations in milliseconds (`…Ms`).
- An error: `{ "error": { "code": "snake_case", "message": "text in Russian" } }`.
- The contract is `apps/web/app/api/types.ts`; the server structs and the Swift, Kotlin and C# models mirror it.

## Interface

- Texts are in `locales/<language>/`: `site.json` and `admin.json` for the website, `apps.json` for the apps, `server.json` and
  `phrases.json` for the server. A new phrase gets ru, en and uk right away; other languages fall back to English for what they lack.
  In the apps the Russian phrase is written directly in code as `L("…")`, and a number with a word as `Format.count`. Check with
  `make languages`. Russian typography: «ёлочки» quotes, dashes, the letter ё, a non-breaking space after short prepositions.
- Admin texts are kept separately, in `admin.json`. The order and contents of the menu are in `app/utils/adminMap.ts`: add a new page
  there and ⌘K finds it right away.
- The icon of a plugin or of what it provides comes only from `components/ui/PluginIcon.vue`; the signs of sections and sources come from `utils/sign.ts`.
- A server refusal is a separate phrase: show it with `useFmt().error(e)`. Show a field error at the field itself, by `ApiFailure.field`.
- Icons and fonts are local. Touch targets on a phone are ≥ 44 pt. Amber is only for the main action, progress and the active choice.
- A screen is done when you have looked at its phone and desktop screenshots with your own eyes and the console has no errors.

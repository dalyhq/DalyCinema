# Как помочь

*[English below](#contributing).*

Ошибки, исправления, переводы и плагины — всё пригодится. Для большой новой возможности сначала откройте обсуждение: проще
договориться до кода, чем после. О дырах в безопасности пишите не в issues, а как сказано в [SECURITY.md](SECURITY.md).

**Что нужно:** Rust (версия — в `rust-toolchain.toml`), [Bun](https://bun.sh), Docker, `ffmpeg` и `fpcalc` (Chromaprint). Для приложений —
Xcode и XcodeGen, Android Studio с JDK 21 или .NET SDK 10.

```bash
make .env up      # Postgres в Docker
make server       # сервер на http://localhost:8500
make web          # сайт на http://localhost:3500
make demo         # демо-медиатека из вымышленных фильмов
make check        # всё, что проверит CI
```

`http://localhost:3500/?mock=1` показывает сайт без сервера, на вымышленных данных.

**Договорённости** — в [docs/conventions.md](docs/conventions.md), почему сделано так, а не иначе, — в [docs/decisions.md](docs/decisions.md).
Интерфейс, комментарии и документация — по-русски. Новые фразы нужны сразу на трёх языках, их проверит `make check`.

- **Свой язык** — папка в `locales/`, код менять не нужно: [locales/README.md](locales/README.md).
- **Свой плагин** — [docs/plugins.md](docs/plugins.md), он живёт в отдельном каталоге.
- В тестах и примерах — только вымышленные названия и люди.

## Права на вашу правку

DalyCinema распространяется под [PolyForm Noncommercial 1.0.0](LICENSE.md): зарабатывать на нём нельзя никому, кроме автора проекта.

Правка остаётся вашей. Присылая её, вы подтверждаете, что вправе ею распоряжаться, и даёте владельцу проекта (Dalynkaa) бессрочное
безвозмездное неисключительное разрешение использовать, менять, распространять и перелицензировать её на любых условиях, в том
числе коммерческих. Не согласны — напишите об этом до слияния.

---

# Contributing

Bug reports, fixes, translations and plugins are welcome. For a larger feature please open a discussion first. Security problems go
through [SECURITY.md](SECURITY.md), not public issues.

You need Rust (pinned in `rust-toolchain.toml`), [Bun](https://bun.sh), Docker, `ffmpeg` and `fpcalc`. `make .env up server` starts the
server, `make web` the site, `make check` runs what CI runs. The interface, comments and docs are written in Russian; you may write
your issue or pull request in English. New interface phrases go into all three dictionaries in `locales/`.

## Rights to your contribution

DalyCinema is licensed under [PolyForm Noncommercial 1.0.0](LICENSE.md): nobody except the project owner may use it commercially.

You keep the copyright to your contribution. By submitting it you confirm that you have the right to do so, and you grant the project
owner (Dalynkaa) a perpetual, worldwide, royalty-free, non-exclusive, irrevocable license to use, modify, distribute, sublicense and
relicense your contribution under any terms, including commercial ones. If you do not agree, say so before the merge.

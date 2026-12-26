# Contributing

English · [Русский](CONTRIBUTING.ru.md) · [Українська](CONTRIBUTING.uk.md)

Bug reports, fixes, translations and plugins are all welcome. For a larger feature please open a discussion first: it is easier to
agree before the code than after. Report security problems as described in [SECURITY.md](SECURITY.md), not in public issues.

**What you need:** Rust (the version is in `rust-toolchain.toml`), [Bun](https://bun.sh), Docker, `ffmpeg` and `fpcalc` (Chromaprint). For the
apps: Xcode and XcodeGen, Android Studio with JDK 21, or .NET SDK 10.

```bash
make .env up      # Postgres in Docker
make server       # the server at http://localhost:8500
make web          # the website at http://localhost:3500
make demo         # a demo library of made-up movies
make check        # what CI checks, except the apps
```

`http://localhost:3500/?mock=1` shows the website without a server, on made-up data.

**Conventions** are in [docs/conventions.md](docs/conventions.md); why things are done this way and not another is in
[docs/decisions.md](docs/decisions.md) (in Russian). The interface, comments and docs are written in Russian first; you may write your
issue or pull request in English. New phrases are needed in three languages at once (`ru`, `en`, `uk`), and `make check` verifies that.

- **Your language** is a folder in `locales/`, no code to change: [locales/README.md](locales/README.md).
- **Your plugin**: [docs/plugins.md](docs/plugins.md). It lives in a separate catalog.
- Use only made-up titles and people in tests and examples.

## Rights to your contribution

DalyCinema is licensed under [PolyForm Noncommercial 1.0.0](LICENSE.md): nobody except the project owner may use it commercially.

You keep the copyright to your contribution. By submitting it you confirm that you have the right to do so, and you grant the project
owner (Dalynkaa) a perpetual, worldwide, royalty-free, non-exclusive, irrevocable license to use, modify, distribute, sublicense and
relicense your contribution under any terms, including commercial ones. If you do not agree, say so before the merge.

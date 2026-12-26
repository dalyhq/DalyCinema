# DalyCinema

<p align="center">
  English · <a href="README.ru.md">Русский</a> · <a href="README.uk.md">Українська</a>
</p>

A home cinema on your own server: movies, series and anime from your files, in the browser and in native apps for iPhone, iPad,
Apple TV, Mac, Vision Pro, Android, Android TV, Windows and Meta Quest.

<p align="center">
  <img src="docs/images/home-en.webp" alt="Home screen on Mac" width="100%">
</p>

<p align="center">
  <img src="docs/images/player-en.webp" alt="Player" width="49%">
  <img src="docs/images/title-en.webp" alt="Movie page" width="49%">
  <img src="docs/images/phone-together-en.webp" alt="Watching together on iPhone" width="49%">
  <img src="docs/images/phone-tracks-en.webp" alt="Audio and subtitles" width="49%">
  <img src="docs/images/tv.webp" alt="Android TV and Apple TV" width="49%">
  <img src="docs/images/vision.webp" alt="Vision Pro" width="49%">
</p>

<p align="center"><sub>The screenshots show Blender Foundation films under Creative Commons: <a href="ops/demo/LICENSES.md">list and licenses</a>.</sub></p>

## Install

You need a computer with Docker, x86-64 or ARM64. One command asks for your movie folder and address, creates the passwords and
starts everything:

```sh
curl -fsSL https://github.com/dalyhq/DalyCinema/releases/latest/download/install.sh | sh
```

Open the address it prints. The first person to sign up becomes the administrator, and a short setup asks for folders. Run the
same command again to update.

Prefer to do it yourself? [Docker Compose](docs/self-hosting.md#docker-compose) and [Dokploy](docs/self-hosting.md#dokploy) are
described in the [installation guide](docs/self-hosting.md).

## Apps

Your server offers the apps itself: open `/apps` on it. It takes new versions from
[releases](https://github.com/dalyhq/DalyCinema/releases), and installed apps on Android, Meta Quest, Windows and Mac update through your server.
iPhone, iPad, Apple TV and Vision Pro apps come from the App Store; the link appears on `/apps` once they are published there.

## What it does

- **Audio tracks the way anime releases ship them.** External `.mka` files and subtitles from folders like `Rus Sound/[Studio]` attach to their
  episodes. Your favourite studio and language are remembered.
- **No needless transcoding.** A file is sent as is while the device can play it; otherwise only what gets in the way is converted,
  most often the sound.
- **Skips openings and endings.** The server finds them itself, by chapters and by sound that repeats between episodes.
- **Continues anywhere**, with history, statistics and suggestions based on your taste. Everything is computed on your server.
- **Watch together.** A room by link: pause, seek, episode, speed and audio are shared.
- **For a family.** Everyone gets their own libraries and age limit, shared collections, requests and notifications.
- **Torrents.** The engine is built in: play right away or download to the library. You add the sources; the only one that comes ready
  is the Internet Archive. It can be switched off.
- **Plugins.** Sources, descriptions, subtitles, shelves and pages in one sandboxed `.wasm` file, with a catalogue in the admin panel.
- **Home agent.** If a site needs a home address, sources and plugins go through your computer. On Mac and Windows it is part of the app.
- **Sign-in** by name and password or through any OpenID Connect provider. A TV signs in with a short code.

How to name files: [docs/library.md](docs/library.md). Writing plugins: [docs/plugins.md](docs/plugins.md). Your own programs and API keys:
[docs/api.md](docs/api.md).

## Development

You need Rust, Bun, Docker, ffmpeg and fpcalc (Chromaprint). `make .env up server` starts the server, `make web` the site, `make` lists the
rest. See [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/architecture.md](docs/architecture.md) (in Russian).

To translate DalyCinema into your language, add a folder with dictionaries: [locales/README.md](locales/README.md).

## License

[PolyForm Noncommercial 1.0.0](LICENSE.md). The source code is available: read it, run it, change it, keep a fork and send changes. The one
thing you may not do is make money from it. Plugins you write are yours, under any license ([details](crates/plugin/LICENSE.md)).
Third-party parts are listed in [THIRD-PARTY.md](THIRD-PARTY.md).

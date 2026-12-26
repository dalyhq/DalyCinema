# DalyCinema

<p align="center">
  <a href="README.md">English</a> · Русский · <a href="README.uk.md">Українська</a>
</p>

Домашний кинотеатр на своём сервере: фильмы, сериалы и аниме из ваших файлов — в браузере и в своих приложениях для iPhone, iPad,
Apple TV, Mac, Vision Pro, Android, Android TV, Windows и Meta Quest.

<p align="center">
  <img src="docs/images/home-ru.webp" alt="Главная на Mac" width="100%">
</p>

<p align="center">
  <img src="docs/images/player-ru.webp" alt="Плеер" width="49%">
  <img src="docs/images/title-ru.webp" alt="Страница фильма" width="49%">
  <img src="docs/images/phone-together-ru.webp" alt="Совместный просмотр на iPhone" width="49%">
  <img src="docs/images/phone-tracks-ru.webp" alt="Озвучка и субтитры" width="49%">
  <img src="docs/images/tv.webp" alt="Телевизор" width="49%">
  <img src="docs/images/vision.webp" alt="Vision Pro" width="49%">
</p>

<p align="center"><sub>На снимках — фильмы Blender Foundation под Creative Commons: <a href="ops/demo/LICENSES.md">список и лицензии</a>.</sub></p>

## Установка

Нужен компьютер с Docker, x86-64 или ARM64. Одна команда спросит папку с фильмами и адрес, придумает пароли и всё запустит:

```sh
curl -fsSL https://github.com/dalyhq/DalyCinema/releases/latest/download/install.sh | sh
```

Откройте адрес, который она напечатает. Первый, кто заведёт аккаунт, станет администратором, короткий мастер спросит папки.
Обновить потом — та же команда ещё раз.

Хотите поставить руками — [Docker Compose](docs/self-hosting.ru.md#docker-compose) и [Dokploy](docs/self-hosting.ru.md#dokploy) описаны в
[инструкции](docs/self-hosting.ru.md).

## Приложения

Их предлагает сам сервер: откройте на нём `/apps`. Новые версии он берёт из [выпусков](https://github.com/dalyhq/DalyCinema/releases), а установленные
приложения на Android, Meta Quest, Windows и Mac обновляются через него. Для iPhone, iPad, Apple TV и Vision Pro приложение ставится из
App Store: ссылка появится на `/apps`, когда оно там выйдет.

## Что умеет

- **Озвучки как в аниме-релизах.** Внешние `.mka` и субтитры из папок вроде `Rus Sound/[Студия]` сами цепляются к своей
  серии. Любимая студия и язык запоминаются и подставляются дальше.
- **Без лишнего перекодирования.** Файл отдаётся как есть, пока устройство его понимает; иначе меняется только то, что
  мешает, — чаще всего один звук.
- **Пропуск опенинга и эндинга.** Сервер находит их сам: по главам и по звуку, который повторяется из серии в серию.
- **Продолжить с любого места** на любом устройстве, история, статистика, советы по вкусу. Всё считается на вашем сервере.
- **Смотреть вместе.** Комната по ссылке: пауза, перемотка, серия, скорость и озвучка общие для всех.
- **Для семьи.** Каждому свои медиатеки и возраст, общие подборки, заявки и уведомления о новых сериях.
- **Раздачи — сразу в плеер.** Движок свой: можно смотреть, пока качается, или скачать в медиатеку. Источники добавляете вы, готовый
  один — Internet Archive. Не нужны — выключаются.
- **Плагины.** Источники, описания, субтитры, полки и свои страницы — одним файлом `.wasm` в песочнице, с каталогом прямо в админке.
- **Домашний агент.** Если сайту нужен домашний адрес, источники и плагины ходят через ваш компьютер. На Mac и Windows он внутри
  приложения.
- **Вход** по имени и паролю или через любого провайдера OpenID Connect. Телевизор входит по короткому коду.

Как называть файлы — [docs/library.ru.md](docs/library.ru.md), как писать плагины — [docs/plugins.ru.md](docs/plugins.ru.md), свои программы и ключи —
[docs/api.ru.md](docs/api.ru.md).

## Разработка

Нужны Rust, Bun, Docker, ffmpeg и fpcalc (Chromaprint).

```bash
make .env up
```

```bash
make server
```

```bash
make web
```

`make demo` соберёт демо-медиатеку из вымышленных тайтлов: в ней есть HDR, 10-битное видео, внешние озвучки, субтитры
в старой кодировке. Остальные команды покажет `make`. Как прислать правку — [CONTRIBUTING.ru.md](CONTRIBUTING.ru.md), устройство проекта —
[docs/architecture.md](docs/architecture.md).

Языков сейчас три: русский, украинский и английский. Свой добавляется запросом на слияние: это папка со словарями, код менять не
нужно. Как — в [locales/README.ru.md](locales/README.ru.md).

## Лицензия

[PolyForm Noncommercial 1.0.0](LICENSE.md). Исходный код открыт: его можно читать, запускать у себя, менять, держать свой форк и
присылать правки. Нельзя одно — зарабатывать на нём. Плагины к серверу — ваши, под любой лицензией
([подробнее](crates/plugin/LICENSE.md)). Чужие части перечислены в [THIRD-PARTY.md](THIRD-PARTY.md).

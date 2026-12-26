# DalyCinema

<p align="center">
  <a href="README.md">English</a> · <a href="README.ru.md">Русский</a> · Українська
</p>

Домашній кінотеатр на власному сервері: фільми, серіали та аніме з ваших файлів — у браузері та у власних застосунках для iPhone, iPad,
Apple TV, Mac, Vision Pro, Android, Android TV, Windows і Meta Quest.

<p align="center">
  <img src="docs/images/home-ru.webp" alt="Головна на Mac" width="100%">
</p>

<p align="center">
  <img src="docs/images/player-ru.webp" alt="Плеєр" width="49%">
  <img src="docs/images/title-ru.webp" alt="Сторінка фільму" width="49%">
  <img src="docs/images/phone-together-ru.webp" alt="Спільний перегляд на iPhone" width="49%">
  <img src="docs/images/phone-tracks-ru.webp" alt="Озвучення та субтитри" width="49%">
  <img src="docs/images/tv.webp" alt="Телевізор" width="49%">
  <img src="docs/images/vision.webp" alt="Vision Pro" width="49%">
</p>

<p align="center"><sub>На знімках — фільми Blender Foundation під Creative Commons: <a href="ops/demo/LICENSES.md">список і ліцензії</a>.</sub></p>

## Встановлення

Потрібен комп’ютер із Docker, x86-64 або ARM64. Одна команда спитає теку з фільмами та адресу, придумає паролі й усе запустить:

```sh
curl -fsSL https://github.com/dalyhq/DalyCinema/releases/latest/download/install.sh | sh
```

Відкрийте адресу, яку вона надрукує. Перший, хто створить обліковий запис, стане адміністратором, короткий майстер спитає теки.
Оновити потім — та сама команда ще раз.

Хочете встановити вручну — [Docker Compose](docs/self-hosting.uk.md#docker-compose) і [Dokploy](docs/self-hosting.uk.md#dokploy) описано в
[інструкції](docs/self-hosting.uk.md).

## Застосунки

Їх пропонує сам сервер: відкрийте на ньому `/apps`. Нові версії він бере з [випусків](https://github.com/dalyhq/DalyCinema/releases), а встановлені
застосунки на Android, Meta Quest, Windows і Mac оновлюються через нього. Для iPhone, iPad, Apple TV і Vision Pro застосунок ставиться з
App Store: посилання з’явиться на `/apps`, коли він там вийде.

## Що вміє

- **Озвучення як в аніме-релізах.** Зовнішні `.mka` і субтитри з тек на кшталт `Rus Sound/[Студія]` самі чіпляються до своєї серії.
  Улюблена студія та мова запам’ятовуються.
- **Без зайвого перекодування.** Файл віддається як є, поки пристрій його розуміє; інакше змінюється лише те, що заважає, — найчастіше
  сам звук.
- **Пропуск опенінгу та ендингу.** Сервер знаходить їх сам: за розділами та за звуком, що повторюється із серії в серію.
- **Продовжити з будь-якого місця** на будь-якому пристрої, історія, статистика, поради за смаком. Усе рахується на вашому сервері.
- **Дивитися разом.** Кімната за посиланням: пауза, перемотування, серія, швидкість та озвучення спільні для всіх.
- **Для родини.** Кожному свої медіатеки та вік, спільні добірки, заявки й сповіщення про нові серії.
- **Роздачі — одразу в плеєр.** Рушій свій: можна дивитися, поки завантажується, або завантажити в медіатеку. Джерела додаєте ви, готове
  одне — Internet Archive. Не потрібні — вимикаються.
- **Плагіни.** Джерела, описи, субтитри, полиці та свої сторінки — одним файлом `.wasm` у пісочниці, з каталогом просто в адмінці.
- **Домашній агент.** Якщо сайту потрібна домашня адреса, джерела й плагіни ходять через ваш комп’ютер. На Mac і Windows він усередині
  застосунку.
- **Вхід** за іменем і паролем або через будь-якого провайдера OpenID Connect. Телевізор входить за коротким кодом.

Як називати файли — [docs/library.uk.md](docs/library.uk.md), як писати плагіни — [docs/plugins.uk.md](docs/plugins.uk.md), свої програми та
ключі — [docs/api.uk.md](docs/api.uk.md).

## Розробка

Потрібні Rust, Bun, Docker, ffmpeg і fpcalc (Chromaprint). `make .env up server` запускає сервер, `make web` — сайт, решту команд покаже
`make`. Як надіслати правку — [CONTRIBUTING.uk.md](CONTRIBUTING.uk.md). Своя мова додається текою зі словниками:
[locales/README.uk.md](locales/README.uk.md).

## Ліцензія

[PolyForm Noncommercial 1.0.0](LICENSE.md). Вихідний код відкритий: його можна читати, запускати в себе, змінювати, тримати свій форк і
надсилати правки. Не можна одного — заробляти на ньому. Плагіни до сервера — ваші, під будь-якою ліцензією
([докладніше](crates/plugin/LICENSE.md)). Чужі частини перелічено в [THIRD-PARTY.md](THIRD-PARTY.md).

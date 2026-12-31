# Как выпустить версию

Приложения собираются на Mac разработчика: ключи подписи его не покидают. Образ сервера собирает GitHub по тегу.

1. `python3 tools/version.py 1.3.0` — одна версия у сервера и всех приложений. Раздел `## 1.3.0` в `CHANGELOG.md` станет текстом выпуска,
   тот же раздел нужен в `CHANGELOG.ru.md` и `CHANGELOG.uk.md`.
2. `make check`, живые проверки, коммит, `main` на GitHub.
3. `ops/release.sh build пользователь@компьютер-с-Windows` — apk для Android и Meta Quest, dmg, exe, их суммы и подписи в
   `build/release/1.3.0`. Нужны `~/.android/dalycinema-keystore.properties`, сертификат Developer ID и ключ App Store Connect.
4. `ops/release.sh draft` — тег `v1.3.0` и черновик выпуска. По тегу запустится сборка образов.
5. Дождитесь зелёных «Образов» в Actions и опубликуйте черновик. Серверы увидят версию в течение шести часов.
6. `ops/release.sh sentry` — выпуск, карты кода сайта и имена функций приложений в Sentry: ошибки и сбои покажут место в исходнике. Запускать на том же Mac, где собирали: таблицы Android и символы Mac лежат в `build/apps/symbols`, архивы App Store — в `apps/apple/build/appstore`. Нужен вход `sentry auth login`.

В первый раз образ на GitHub закрытый: Packages → `dalycinema` → Package settings → Change visibility → Public. Иначе установщик его не
скачает.

В App Store версия уходит отдельно: `apps/apple/scripts/appstore.sh` и `ops/app-store`.

## Что лежит в выпуске

| Файл | Кому |
| --- | --- |
| `DalyCinema-*.apk`, `DalyCinema-Quest-*.apk`, `*.dmg`, `*.exe` | серверу — он раздаёт их людям — и тем, кто качает руками |
| `signatures.json` | подписи файлов: без своей подписи приложение для Windows обновление не поставит |
| `install.sh`, `docker-compose.yml` | установка сервера; в ссылках — `releases/latest/download/…` |
| `checksums.txt` | проверить скачанное: `shasum -a 256 -c checksums.txt` |

## Переезд в другой репозиторий

`python3 tools/version.py --repo владелец/имя` меняет адрес в коде, ссылках, имени образа и шаблоне Dokploy. Имя образа —
`ghcr.io/<владелец>/dalycinema`.

# Все настройки сервера. Скопируйте нужное в .env рядом с docker-compose.yml (права 600). Пустое значение равно отсутствующему.
# install.sh заполняет обязательное сам.

# ─── Обязательное ───
# Адрес, по которому открывают сайт: от него зависят вход и защита от чужих сайтов
DALYCINEMA_PUBLIC_URL=http://localhost:8500
# openssl rand -hex 32
DALYCINEMA_SECRET_KEY=
# openssl rand -hex 24 — только для docker compose
POSTGRES_PASSWORD=
# Папка с фильмами и сериалами на этом компьютере — только для docker compose
MEDIA_DIR=/srv/media
# Порт на этом компьютере; 127.0.0.1:8500 — только для своего обратного прокси
# HTTP_PORT=8500
# Кому принадлежат файлы медиатеки: id -u и id -g
# PUID=1000
# PGID=1000
# HTTPS для своего домена без лишних настроек: сертификат получит контейнер https. Адрес сайта тогда — https://<домен>
# COMPOSE_PROFILES=https
# DALYCINEMA_HOST=cinema.example.com
# Версия образа. latest — последняя вышедшая, 1.2 — исправления одной версии
# IMAGE_TAG=latest

# ─── Вход ───
# Ничего не задано — люди входят по имени и паролю, а первый, кто откроет сайт, станет администратором.
# С провайдером ниже свои аккаунты выключаются сами; true или false решает за сервер
# DALYCINEMA_LOCAL_AUTH=
# Аварийный вход администратора, не короче 32 знаков: openssl rand -hex 24
DALYCINEMA_ADMIN_PASSWORD=
# Любой провайдер OpenID Connect. redirect_uri: <PUBLIC_URL>/api/auth/oidc/callback
DALYCINEMA_OIDC_ISSUER=
DALYCINEMA_OIDC_CLIENT_ID=
DALYCINEMA_OIDC_CLIENT_SECRET=
# Как назвать кнопку входа; пусто — адресом провайдера
DALYCINEMA_OIDC_TITLE=
# Claim и его значения, которые дают роль администратора (по умолчанию roles и admin)
DALYCINEMA_OIDC_ADMIN_CLAIM=
DALYCINEMA_OIDC_ADMIN_VALUES=
# DalyHub: обычно его подключают кодом на сайте. Его адрес и токен этого сервера; DALYCINEMA_OIDC_* выше — тогда того же DalyHub
# DALYCINEMA_HUB_URL=
# DALYCINEMA_HUB_TOKEN=

# Только для сервера, который показывают незнакомым: временный гость по кнопке и один зритель с паролем (от 12 знаков)
# DALYCINEMA_DEMO=true
# Почта или логин человека, чьи списки, оценки и места просмотра получит гость
# DALYCINEMA_DEMO_LIKE=
DALYCINEMA_LOCAL_LOGIN=
DALYCINEMA_LOCAL_PASSWORD=

# ─── Необязательное ───
# Убрать раздачи, источники и слежение; убрать заявки
# DALYCINEMA_DOWNLOADS=false
# DALYCINEMA_REQUESTS=false
# Не обращаться к TMDB, AniList, Jikan и TVmaze: только свои медиатеки, описания — из файлов .nfo
# DALYCINEMA_CATALOGS=false
# Описания и постеры фильмов на русском. Без ключа работают AniList (аниме), TVmaze (сериалы) и файлы .nfo
DALYCINEMA_TMDB_KEY=
# Порт для входящих соединений раздач (TCP). В docker compose его надо ещё и открыть: см. docs/self-hosting.ru.md
DALYCINEMA_TORRENT_PORT=
# Слежение, в секундах: как часто искать только что вышедшую серию (старые ищутся реже, кратно этому)
# и через сколько без новых данных менять раздачу на другую
# DALYCINEMA_FOLLOW_EVERY=1800
# DALYCINEMA_FOLLOW_STALL=21600
# Разрешить вебхуки на http и адреса домашней сети, например для Home Assistant
# DALYCINEMA_WEBHOOKS_HOME=true
# Брать файлы плагинов и каталоги по http и из домашней сети: удобно, когда пишете свой
# DALYCINEMA_PLUGINS_HOME=true
# Папка с файлами .wasm, которые предложит встроенный каталог плагинов. В готовом образе уже задана
# DALYCINEMA_PLUGINS_DIR=
# Каталог плагинов DalyCinema: по умолчанию — из репозитория на GitHub. Свой адрес или off, если интернета у сервера нет
# DALYCINEMA_PLUGINS_CATALOG=
# Папка с моделью для поиска по описанию (model.onnx и tokenizer.json), если скачивать её серверу нельзя. Обычно не нужно
# DALYCINEMA_MODELS_DIR=
# Откуда брать приложения и узнавать о новых версиях: владелец/репозиторий на GitHub, для своего форка — свой. off — ниоткуда
# DALYCINEMA_RELEASES=
# Папка со своими сборками приложений: DalyCinema-<версия>-<сборка>.apk, .exe и .dmg. По умолчанию — apps внутри DALYCINEMA_DATA_DIR
# DALYCINEMA_APPS_DIR=
# Страница приложения для iPhone, iPad и Apple TV. По умолчанию — наша, когда она откроется; off — не предлагать
# DALYCINEMA_APP_STORE_URL=
# Зеркала TMDB, AniList, Jikan (какие серии — филлеры) и Hugging Face, если сами они недоступны
# DALYCINEMA_TMDB_URL=
# DALYCINEMA_ANILIST_URL=
# DALYCINEMA_JIKAN_URL=
# DALYCINEMA_MODELS_URL=
# DALYCINEMA_GITHUB_URL=

# ─── Движок раздач отдельным контейнером ───
# Обычно не нужно: он работает внутри сервера. Задавайте обе строки вместе
# COMPOSE_PROFILES=torrents
# openssl rand -hex 32
DALYCINEMA_TORRENTS_TOKEN=

# ─── Запуск без docker ───
# DALYCINEMA_DATABASE_URL=postgres://dalycinema:dalycinema@localhost:5500/dalycinema
# DALYCINEMA_LISTEN=127.0.0.1:8500
# DALYCINEMA_DATA_DIR=data
# DALYCINEMA_MEDIA_ROOTS=media
# Отдельный движок: cargo run -p dalycinema-torrents с тем же токеном и той же DALYCINEMA_DATA_DIR
# DALYCINEMA_TORRENTS_URL=http://127.0.0.1:8600
# DALYCINEMA_TORRENTS_LISTEN=127.0.0.1:8600

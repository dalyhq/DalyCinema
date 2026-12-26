#!/bin/sh
# DalyCinema на своём сервере одной командой:
#   curl -fsSL https://github.com/dalyhq/DalyCinema/releases/latest/download/install.sh | sh
# Повторный запуск обновляет. Что делает: проверяет Docker, спрашивает папку с фильмами и адрес, придумывает пароли, кладёт
# docker-compose.yml и .env в ~/dalycinema и запускает. Больше на компьютере ничего не меняет.
#
# Без вопросов — переменными: DALYCINEMA_DIR (куда ставить), MEDIA_DIR, ADDRESS (http://192.168.1.10:8500 или https://cinema.example.com),
# YES=1 — на всё «да».
set -eu

REPO=dalyhq/DalyCinema
FROM="${DALYCINEMA_FROM:-https://github.com/$REPO/releases/latest/download}"
DIR="${DALYCINEMA_DIR:-$HOME/dalycinema}"

case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in ru* | uk* | be* | kk*) RU=1 ;; *) RU= ;; esac
say() { if [ -n "$RU" ]; then printf '%s\n' "$1"; else printf '%s\n' "$2"; fi; }
fail() { say "$1" "$2" >&2; exit 1; }
# Скрипт приходит по конвейеру, поэтому отвечают с терминала, а не со стандартного ввода
if [ -z "${YES:-}" ] && ( : < /dev/tty ) 2> /dev/null; then ASK=1; else ASK=; fi
ask() { # вопрос по-русски, по-английски, ответ по умолчанию → REPLY
  REPLY=$3
  [ -n "$ASK" ] || return 0
  if [ -n "$RU" ]; then printf '%s [%s]: ' "$1" "$3" > /dev/tty; else printf '%s [%s]: ' "$2" "$3" > /dev/tty; fi
  IFS= read -r answer < /dev/tty || answer=
  [ -z "$answer" ] || REPLY=$answer
}
agree() { ask "$1 (y/n)" "$2 (y/n)" y; case "$REPLY" in [YyДд]*) return 0 ;; *) return 1 ;; esac; }
secret() { od -An -N32 -tx1 /dev/urandom | tr -d ' \n'; }
get() { curl -fsSL --retry 3 "$FROM/$1" -o "$2"; }

command -v curl > /dev/null || fail 'Нужен curl.' 'curl is required.'

# ─── Docker ───
if ! command -v docker > /dev/null; then
  if [ "$(uname -s)" = Linux ] && [ -n "$ASK" ] && agree 'Docker не найден. Поставить его официальным скриптом get.docker.com?' 'Docker is not installed. Install it with the official get.docker.com script?'; then
    curl -fsSL https://get.docker.com | sh
  else
    fail 'Сначала поставьте Docker: https://docs.docker.com/get-started/get-docker/' 'Please install Docker first: https://docs.docker.com/get-started/get-docker/'
  fi
fi
SUDO=
# Стандартный ввод — это сам скрипт: без /dev/null docker прочитал бы его остаток
dock() { $SUDO docker "$@" < /dev/null; }
if ! dock info > /dev/null 2>&1; then
  if [ "$(id -u)" != 0 ] && command -v sudo > /dev/null && sudo docker info > /dev/null 2>&1; then
    SUDO=sudo
  else
    fail 'Docker стоит, но не отвечает. Запустите его и повторите.' 'Docker is installed but not running. Start it and try again.'
  fi
fi
dock compose version > /dev/null 2>&1 || fail 'Нужен Docker Compose версии 2: https://docs.docker.com/compose/install/' 'Docker Compose v2 is required: https://docs.docker.com/compose/install/'

mkdir -p "$DIR"
cd "$DIR"
umask 077

# ─── Уже стоит: обновление ───
if [ -f .env ]; then
  say "Обновляю $DIR" "Updating $DIR"
  # Свой docker-compose.yml мог быть исправлен руками: прежний остаётся рядом
  get docker-compose.yml .compose.new
  if ! cmp -s .compose.new docker-compose.yml; then
    [ ! -f docker-compose.yml ] || cp docker-compose.yml docker-compose.old.yml
    [ ! -f docker-compose.yml ] || say 'docker-compose.yml обновлён, прежний — docker-compose.old.yml. Свои правки держите в docker-compose.override.yml' 'docker-compose.yml is updated, the previous one is docker-compose.old.yml. Keep your changes in docker-compose.override.yml'
  fi
  mv .compose.new docker-compose.yml
  dock compose pull
  if [ -n "$(dock compose ps -q db 2> /dev/null)" ]; then
    say 'Сохраняю копию базы…' 'Backing up the database…'
    dock compose exec -T db pg_dump -U dalycinema -Z 6 dalycinema > .dump.new
    mv .dump.new before-update.sql.gz
  fi
  dock compose up -d --wait --remove-orphans
  say 'Готово.' 'Done.'
  exit 0
fi

# ─── Первый запуск ───
say 'DalyCinema — домашний кинотеатр на своём сервере.' 'DalyCinema — a home cinema on your own server.'
if [ -n "${MEDIA_DIR:-}" ]; then REPLY=$MEDIA_DIR; else ask 'Папка с фильмами и сериалами' 'Folder with your movies and series' "$DIR/media"; fi
case "$REPLY" in "~") media=$HOME ;; "~/"*) media=$HOME/${REPLY#"~/"} ;; /*) media=$REPLY ;; *) media=$DIR/$REPLY ;; esac
# Кавычки и переводы строк испортили бы .env
case "$media" in *\'* | *'
'*) fail 'В пути к папке не должно быть кавычек.' 'The folder path must not contain quotes.' ;; esac
[ -d "$media" ] || { mkdir -p "$media" 2> /dev/null || fail "Не получилось создать папку $media" "Could not create $media"; chmod 755 "$media"; }
# Файлы пишутся от имени владельца папки: так их не придётся потом отбирать у root
owner=$(ls -ldn "$media" | awk '{print $3 ":" $4}')
if [ "${owner%%:*}" = 0 ] && [ "$(id -u)" != 0 ]; then owner="$(id -u):$(id -g)"; fi

port=8500
while curl -s -o /dev/null --max-time 2 "http://127.0.0.1:$port/" || [ $? -ne 7 ]; do port=$((port + 1)); [ $port -lt 8520 ] || fail 'Не нашёл свободного порта.' 'No free port found.'; done
if [ "$(uname -s)" = Darwin ]; then ip=$(ipconfig getifaddr en0 2> /dev/null || ipconfig getifaddr en1 2> /dev/null || true); else ip=$(ip route get 1.1.1.1 2> /dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p'); [ -n "$ip" ] || ip=$(hostname -I 2> /dev/null | awk '{print $1}'); fi
if [ -n "${ADDRESS:-}" ]; then REPLY=$ADDRESS; else
  say 'Адрес, по которому будете открывать сайт. Есть домен — впишите https://cinema.example.com: сертификат сервер получит сам.' \
    'The address you will open. If you have a domain, enter https://cinema.example.com: the server gets a certificate by itself.'
  ask 'Адрес' 'Address' "http://${ip:-localhost}:$port"
fi
url=${REPLY%/}
case "$url" in http://* | https://*) ;; *.*[a-z]) url="https://$url" ;; *) url="http://$url" ;; esac
printf '%s' "$url" | LC_ALL=C grep -Eq '^https?://[A-Za-z0-9.-]+(:[0-9]+)?$' || fail "Не похоже на адрес: $url" "This is not an address: $url"

listen=$port profiles='' host=''
case "$url" in
  https://*:*) listen=127.0.0.1:$port ;;
  https://*)
    host=${url#https://}
    busy=
    for p in 80 443; do curl -s -o /dev/null --max-time 2 "http://127.0.0.1:$p/" && busy=1 || [ $? -eq 7 ] || busy=1; done
    listen=127.0.0.1:$port
    if [ -n "$busy" ]; then
      say "Порты 80 и 443 заняты: HTTPS оставляю вашему веб-серверу. Направьте $host на 127.0.0.1:$port" "Ports 80 and 443 are in use, so HTTPS is up to your web server. Point $host to 127.0.0.1:$port"
    else
      profiles=https
    fi
    ;;
  http://*:*) listen=${url##*:} ;;
  *) listen=80 ;;
esac

get docker-compose.yml docker-compose.yml
cat > .env.new << END
# Настройки DalyCinema. Все строки, которые можно добавить:
# https://github.com/$REPO/blob/main/.env.example
DALYCINEMA_PUBLIC_URL=$url
MEDIA_DIR='$media'
HTTP_PORT=$listen
PUID=${owner%%:*}
PGID=${owner##*:}
COMPOSE_PROFILES=$profiles
DALYCINEMA_HOST=$host

# Не теряйте: этим ключом зашифрованы пароли источников и копии с сайта
DALYCINEMA_SECRET_KEY=$(secret)
POSTGRES_PASSWORD=$(secret)
END
# Имя файл получает последним: прерванная установка начнётся сначала, а не прикинется обновлением
mv .env.new .env

say 'Скачиваю и запускаю, это несколько минут…' 'Downloading and starting, this takes a few minutes…'
dock compose pull
dock compose up -d --wait || { dock compose logs --tail 30 app; fail "Не запустилось. Журнал — выше, настройки — в $DIR/.env" "It did not start. See the log above; the settings are in $DIR/.env"; }

say "
Готово. Откройте $url — первый, кто войдёт, станет администратором.
Обновить потом: та же команда ещё раз. Настройки и файлы — в $DIR" "
Done. Open $url — the first person to sign up becomes the administrator.
To update later, run the same command again. Settings and files are in $DIR"

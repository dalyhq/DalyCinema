#!/usr/bin/env bash
# Снимок демо-сервера и ночной возврат к нему. Лежит в ~/dalycinema-demo, кладёт deploy.sh.
#   ./reset.sh snapshot — запомнить нынешнее состояние (после seed.py)
#   ./reset.sh          — вернуть к снимку; по ночам это делает cron
# Копия базы (CREATE DATABASE … TEMPLATE), а не дамп: точна и занимает секунды.
set -euo pipefail
cd "$(dirname "$0")"
dc="docker compose"
sql() { $dc exec -T db psql -U dalycinema -d postgres -v ON_ERROR_STOP=1 -qc "$1"; }
# Копировать можно только базу, к которой никто не подключён. Что бы ни случилось, сервер поднимаем обратно
trap '$dc start app >/dev/null 2>&1' EXIT

if [ "${1:-}" = snapshot ]; then
  $dc stop app >/dev/null 2>&1
  sql "DROP DATABASE IF EXISTS snapshot"
  sql "CREATE DATABASE snapshot TEMPLATE dalycinema"
  tar -C data -cf snapshot.part . && mv snapshot.part snapshot.tar
  echo "$(date -Is) снимок готов, файлов на $(du -h snapshot.tar | cut -f1)"
  exit
fi
[ -f snapshot.tar ] || { echo "снимка ещё нет: ./reset.sh snapshot"; exit 1; }
$dc stop app >/dev/null 2>&1
sql "DROP DATABASE IF EXISTS dalycinema WITH (FORCE)"
sql "CREATE DATABASE dalycinema TEMPLATE snapshot"
find data -mindepth 1 -delete
tar -C data -xf snapshot.tar
echo "$(date -Is) демо возвращено к снимку"

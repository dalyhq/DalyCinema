#!/usr/bin/env bash
# Выкладка текущего коммита в ~/dalycinema на сервере; образ собирается там же (ARM64).
#   DALYCINEMA_HOST=user@host ops/deploy.sh
# ~/dalycinema/.env не трогается: создайте его до первой выкладки (список переменных — в docker-compose.prod.yml).
set -euo pipefail
HOST=${DALYCINEMA_HOST:?укажите DALYCINEMA_HOST=user@host}
cd "$(dirname "$0")/.."
if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
  echo "внимание: есть незакоммиченные изменения — выкладывается только HEAD" >&2
fi
sha=$(git rev-parse --short HEAD)
git archive --format=tar HEAD | ssh "$HOST" "set -e
  rm -rf ~/dalycinema/.release && mkdir -p ~/dalycinema/.release
  tar -x -C ~/dalycinema/.release
  rsync -a --delete --exclude=/.env --exclude=/.release --exclude=/media/ ~/dalycinema/.release/ ~/dalycinema/
  rm -rf ~/dalycinema/.release
  echo $sha > ~/dalycinema/REVISION"
ssh -o ServerAliveInterval=30 -o ServerAliveCountMax=6 "$HOST" "cd ~/dalycinema \
  && docker compose --env-file .env -f ops/docker-compose.prod.yml up -d --build --remove-orphans \
  && docker compose --env-file .env -f ops/docker-compose.prod.yml ps --format 'table {{.Service}}\t{{.Status}}'"
echo "выложен $sha"

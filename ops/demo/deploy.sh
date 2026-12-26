#!/usr/bin/env bash
# Демо-сервер: последний коммит этой копии → ~/dalycinema-demo на сервере, образ dalycinema:demo собирается там же.
#   ops/demo/deploy.sh ubuntu@203.0.113.5 [--no-build]
# Настоящий кинотеатр (~/dalycinema) не трогает. Первый раз после неё на сервере: ./fetch.py && ./seed.py && ./reset.sh snapshot
set -euo pipefail
host=${1:?кому: ops/demo/deploy.sh пользователь@сервер}; dir=dalycinema-demo
cd "$(dirname "$0")/../.."
src=$(mktemp -d); trap 'rm -rf "$src"' EXIT
git archive HEAD | tar -x -C "$src"
ssh "$host" "mkdir -p $dir/src $dir/data $dir/media"
rsync -az --delete "$src/" "$host:$dir/src/"
rsync -az "$src"/ops/demo/{compose.yml,films.json,fetch.py,seed.py,reset.sh} "$host:$dir/"
rsync -az "$src/apps/apple/Shared/Resources/Fonts/Onest-Bold.ttf" "$host:$dir/font.ttf"
ssh "$host" "set -e; cd $dir; chmod +x fetch.py seed.py reset.sh
  if [ ! -f .env ]; then umask 077
    { echo SITE_ADDRESS=demo-cinema.daly.rest
      echo POSTGRES_PASSWORD=\$(openssl rand -hex 24)
      echo DALYCINEMA_SECRET_KEY=\$(openssl rand -hex 32)
      echo DALYCINEMA_ADMIN_PASSWORD=\$(openssl rand -hex 24)
      echo DEMO_REVIEW_PASSWORD=\$(openssl rand -hex 8); } > .env
  fi
  grep -q ^APP_USER= .env || echo APP_USER=\$(id -u):\$(id -g) >> .env
  [ '${2:-}' = --no-build ] || docker build -f src/infra/Dockerfile -t dalycinema:demo src > build.log 2>&1 || { tail -30 build.log; exit 1; }
  docker compose up -d --wait
  line='30 3 * * * \$HOME/$dir/reset.sh >> \$HOME/$dir/reset.log 2>&1'
  crontab -l 2>/dev/null | grep -qF '$dir/reset.sh' || { crontab -l 2>/dev/null || true; echo \"\$line\"; } | crontab -"
echo "демо обновлено: $(git log --oneline -1)"

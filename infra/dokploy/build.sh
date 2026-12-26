#!/usr/bin/env bash
# import.base64 — весь шаблон одной строкой для Dokploy (Advanced → Import): docker-compose.yml и template.toml.
# С --check только сверяет файл с исходниками: это делает CI.
set -euo pipefail
cd "$(dirname "$0")"
made="$(python3 -c 'import base64, json; print(base64.b64encode(json.dumps({"compose": open("docker-compose.yml", encoding="utf8").read(), "config": open("template.toml", encoding="utf8").read()}, ensure_ascii=False).encode()).decode())')"
if [ "${1:-}" = --check ]; then
  [ "$made" = "$(cat import.base64)" ] || { echo "infra/dokploy/import.base64 устарел: infra/dokploy/build.sh"; exit 1; }
else
  printf '%s\n' "$made" > import.base64
fi

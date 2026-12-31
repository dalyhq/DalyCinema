#!/bin/bash
# Выпуск на GitHub: приложения, их подписи и файлы для установки сервера. Собирается здесь: ключи подписи Mac не покидают.
#   ops/release.sh build пользователь@компьютер-с-Windows   — собрать всё в build/release/<версия>
#   ops/release.sh draft                                    — отправить тег и сделать черновик выпуска
#   ops/release.sh sentry                                   — после публикации: выпуск, карты кода и имена функций приложений в Sentry
# Черновик публикуют на GitHub руками, когда «Образы» в Actions позеленеют: сразу после этого серверы увидят новую версию.
# Версию ставит tools/version.py, что нового — раздел в CHANGELOG.md и его переводах. Собрать часть: ONLY="android quest" ops/release.sh build …
set -euo pipefail
cd "$(dirname "$0")/.."
version="$(python3 tools/version.py)"
python3 tools/version.py --check > /dev/null || { python3 tools/version.py --check; exit 1; }
repo="$(sed -n 's#^repository = "https://github.com/\(.*\)"#\1#p' Cargo.toml)"
out="$PWD/build/release/$version"
notes() { awk -v v="## $version" '$0 == v || index($0, v " ") == 1 {on = 1; next} on && /^## / {exit} on' CHANGELOG.md; }
[ -n "$(notes | tr -d '[:space:]')" ] || { echo "в CHANGELOG.md нет раздела «## $version»"; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "сначала закоммитьте всё: выпуск собирается из коммита"; exit 1; }

last() { find build/apps -maxdepth 1 -name "$1" | sort -V | tail -1; }

build() {
  export BUILD="${BUILD:-$(date +%Y%m%d%H%M)}"
  mkdir -p "$out"
  for what in ${ONLY:-android quest mac windows}; do
    if [ "$what" = windows ]; then ops/apps.sh windows "${1:?кто соберёт exe: пользователь@компьютер}"; else ops/apps.sh "$what"; fi
  done
}

collect() {
  mkdir -p "$out"
  local file missing=
  for name in "DalyCinema-$version-*.apk" "DalyCinema-Quest-$version-*.apk" "DalyCinema-$version-*.dmg" "DalyCinema-$version-*.exe"; do
    file="$(last "$name")"
    if [ -n "$file" ]; then cp "$file" "$out/"; else missing=1; echo "нет файла $name"; fi
  done
  [ -z "$missing" ] || exit 1
  cp install.sh infra/selfhost/docker-compose.yml "$out/"
  (
    cd "$out"
    "$OLDPWD/ops/sign.sh" DalyCinema-*.apk DalyCinema-*.dmg DalyCinema-*.exe
    python3 - > signatures.json << 'PY'
import json, pathlib
print(json.dumps({p.name[:-4]: p.read_text() for p in sorted(pathlib.Path(".").glob("*.sig"))}, indent=1))
PY
    shasum -a 256 DalyCinema-*.apk DalyCinema-*.dmg DalyCinema-*.exe install.sh docker-compose.yml > checksums.txt
  )
  ls -lh "$out" | awk 'NR > 1 {print $5, $9}'
}

draft() {
  # Тег унёс бы с собой всю историю, которой на GitHub ещё нет
  [ "$(gh api "repos/$repo/commits/main" --jq .sha 2> /dev/null)" = "$(git rev-parse HEAD)" ] || { echo "main в $repo — другой коммит: сначала отправьте его туда"; exit 1; }
  collect
  git rev-parse -q --verify "refs/tags/v$version" > /dev/null || git tag -a "v$version" -m "DalyCinema $version"
  [ "$(git rev-list -n1 "v$version")" = "$(git rev-parse HEAD)" ] || { echo "тег v$version стоит на другом коммите"; exit 1; }
  git push "https://github.com/$repo.git" "refs/tags/v$version"
  { notes; printf '\n[Русский](https://github.com/%s/blob/v%s/CHANGELOG.ru.md) · [Українська](https://github.com/%s/blob/v%s/CHANGELOG.uk.md)\n' "$repo" "$version" "$repo" "$version"; } | gh release create "v$version" --repo "$repo" --draft --verify-tag --title "DalyCinema $version" --notes-file - \
    "$out"/DalyCinema-*.apk "$out"/DalyCinema-*.dmg "$out"/DalyCinema-*.exe "$out"/{install.sh,docker-compose.yml,signatures.json,checksums.txt}
  echo "Черновик готов. Дождитесь образов и опубликуйте: https://github.com/$repo/releases"
}

# Имена функций для сбоев приложений: таблицы R8 и символы Apple с этого Mac, исходники не уходят. Чего нет, то пропускается с предупреждением
symbols() {
  local project=$1 kept="build/apps/symbols/$version" flavor id archive plist found=
  for flavor in handset quest; do
    [ -f "$kept/$flavor.txt" ] || { echo "нет таблицы имён $flavor: сбои этой сборки Android останутся без имён"; continue; }
    # Тот же номер считает сервер (problems.rs, mapping)
    id="$(python3 -c 'import sys, uuid; print(uuid.uuid5(uuid.NAMESPACE_DNS, sys.argv[1]))' "dalycinema-$flavor-$version")"
    sentry debug-files proguard upload "$project" "$kept/$flavor.txt" --uuid "$id"
  done
  if [ -d "$kept/mac.dSYM" ]; then sentry debug-files upload "$project" "$kept/mac.dSYM"; else echo "нет символов приложения для Mac"; fi
  for archive in apps/apple/build/appstore/*/DalyCinema.xcarchive; do
    plist="$archive/Info.plist"
    [ -f "$plist" ] && [ "$(plutil -extract ApplicationProperties.CFBundleShortVersionString raw "$plist" 2>/dev/null)" = "$version" ] || continue
    found=1; sentry debug-files upload "$project" "$archive/dSYMs"
  done
  [ -n "$found" ] || echo "нет архивов App Store для $version: сбои на iPhone, iPad и Vision Pro останутся без имён"
}

# Ключ — вход программы sentry на этом Mac (sentry auth login): в репозитории и на GitHub его нет
sentry_release() {
  local project="dalynkaa/dalycinema" name="dalycinema@$version" maps run
  gh release view "v$version" --repo "$repo" --json isDraft --jq .isDraft | grep -qx false || { echo "v$version ещё не опубликована"; exit 1; }
  run="$(gh run list --repo "$repo" --workflow images.yml --branch "v$version" --status success --limit 1 --json databaseId --jq '.[0].databaseId // empty')"
  [ -n "$run" ] || { echo "«Образы» для v$version ещё не собраны"; exit 1; }
  maps="$(mktemp -d)"
  # Имя папки — сразу: при выходе из программы переменной функции уже нет
  trap "rm -rf '$maps'" EXIT
  gh run download "$run" --repo "$repo" --pattern 'maps-*' --dir "$maps"
  sentry release view "dalynkaa/$name" > /dev/null 2>&1 || sentry release create "dalynkaa/$name" --project dalycinema --url "https://github.com/$repo/releases/tag/v$version"
  # Сайт собран отдельно для каждой архитектуры, имена файлов могут различаться
  for arch in "$maps"/maps-*; do sentry sourcemap upload "$project" "$arch" --release "$name" --url-prefix 'app:///' --no-rewrite --wait; done
  symbols "$project"
  sentry release finalize "dalynkaa/$name"
}

case "${1:-}" in sentry) sentry_release ;; build) shift; build "$@"; collect ;; collect) collect ;; draft) draft ;; *) sed -n '2,8p' "$0"; exit 1 ;; esac

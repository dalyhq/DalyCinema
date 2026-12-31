#!/bin/bash
# Готовые приложения для сайта: собрать, подписать и положить на сервер.
#   ops/apps.sh android              — apk на телефон, планшет и телевизор
#   ops/apps.sh quest                — apk на шлем Meta Quest
#   ops/apps.sh mac                  — dmg: подпись Developer ID и заверение Apple
#   ops/apps.sh publish user@host    — отправить последние файлы из build/apps в папку apps на сервере (сайт предложит их сам)
#   ops/apps.sh windows user@pc      — exe: собирает компьютер с Windows по SSH, готовый файл возвращается сюда
# BUILD=202612241830 — номер сборки вместо нынешнего времени, DEMO=https://… — демо-сервер на экране подключения Android.
# Ключи — вне репозитория: ~/.android/dalycinema-keystore.properties и ~/.appstoreconnect/dalycinema.env (см. apps/apple/scripts/appstore.sh)
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD; out="$root/build/apps"; mkdir -p "$out"
build="${BUILD:-$(date +%Y%m%d%H%M)}"
version="$(sed -n 's/.*versionName = "\(.*\)"/\1/p' apps/android/app/build.gradle.kts)"

# Сборки Android: handset — телефон, планшет и телевизор, quest — шлем
droid() {
  local flavor=$1 task=$2 prefix=$3
  [ -f "$HOME/.android/dalycinema-keystore.properties" ] || { echo "нет ключа выпуска: ~/.android/dalycinema-keystore.properties"; exit 1; }
  cd "$root/apps/android"
  JAVA_HOME="${JAVA_HOME:-$(/usr/libexec/java_home -v 21)}" ./gradlew -q :core:test ":app:assemble${task}Release" -Pdc.build="$build" -Pdc.demo="${DEMO:-https://demo-cinema.daly.rest}" 2>&1 | { grep -v '^w:' || true; }
  local file="$out/$prefix-$version-$build.apk"
  cp "app/build/outputs/apk/$flavor/release/app-$flavor-release.apk" "$file"
  # По таблице имён Sentry читает сбои этой сборки
  mkdir -p "$out/symbols/$version"; cp "app/build/outputs/mapping/${flavor}Release/mapping.txt" "$out/symbols/$version/$flavor.txt"
  # Обновление поверх прежнего ставится, только если ключ тот же
  JAVA_HOME="${JAVA_HOME:-$(/usr/libexec/java_home -v 21)}" "$(ls -d "$HOME"/Library/Android/sdk/build-tools/* | tail -1)/apksigner" verify --print-certs "$file" | sed -n 's/.*certificate SHA-256 digest: /ключ /p'
  echo "готово: $file"
}

android() { droid handset Handset DalyCinema; }
quest() { droid quest Quest DalyCinema-Quest; }

mac() {
  local env_file="$HOME/.appstoreconnect/dalycinema.env" dmg file
  eval "$(grep -E '^(export )?ASC_[A-Z_]+=[^ ]*$' "$env_file")"
  # Команда записана в самом сертификате
  ASC_TEAM_ID="${ASC_TEAM_ID:-$(security find-identity -v -p codesigning | sed -n 's/.*"Developer ID Application: .*(\([A-Z0-9]*\))".*/\1/p' | head -1)}"
  : "${ASC_KEY_ID:?нет ASC_KEY_ID (см. $env_file)}" "${ASC_ISSUER_ID:?нет ASC_ISSUER_ID (см. $env_file)}" "${ASC_TEAM_ID:?нет сертификата Developer ID Application}"
  work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
  cd "$root/apps/apple"
  xcodegen generate -q
  xcodebuild -project DalyCinema.xcodeproj -scheme DalyCinema-macOS -configuration Release -destination 'generic/platform=macOS' -derivedDataPath "${DERIVED:-$work/derived}" \
    CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY="Developer ID Application" DEVELOPMENT_TEAM="$ASC_TEAM_ID" CODE_SIGN_INJECT_BASE_ENTITLEMENTS=NO OTHER_CODE_SIGN_FLAGS=--timestamp \
    DC_SELF_UPDATE=YES MARKETING_VERSION="$version" CURRENT_PROJECT_VERSION="$build" build > "$out/mac.log" 2>&1 || { grep -E "error:|FAILED" "$out/mac.log" | sort -u | head; exit 1; }
  local app="${DERIVED:-$work/derived}/Build/Products/Release/DalyCinema.app" helper
  helper="$app/Contents/Helpers/dalycinema-agent"
  [ -f "$helper" ] || { echo "приложение собралось без домашнего агента"; exit 1; }
  [ -d "$app/Contents/XPCServices/DalyCinemaUpdater.xpc" ] || { echo "приложение собралось без службы обновления"; exit 1; }
  for arch in $(lipo -archs "$app/Contents/MacOS/DalyCinema"); do lipo "$helper" -verify_arch "$arch" || { echo "агент собран без $arch"; exit 1; }; done
  codesign --verify --strict --deep "$app"
  mkdir -p "$out/symbols/$version"; rm -rf "$out/symbols/$version/mac.dSYM"; ditto "$app.dSYM" "$out/symbols/$version/mac.dSYM"
  mkdir "$work/dmg"; ditto "$app" "$work/dmg/DalyCinema.app"; ln -s /Applications "$work/dmg/Applications"
  file="DalyCinema-$version-$build.dmg"; dmg="$work/$file"
  hdiutil create -quiet -volname DalyCinema -srcfolder "$work/dmg" -fs APFS -format ULFO "$dmg"
  codesign --force --timestamp --sign "Developer ID Application" "$dmg"
  echo "Apple проверяет файл…"
  xcrun notarytool submit "$dmg" --key "$HOME/.appstoreconnect/private_keys/AuthKey_$ASC_KEY_ID.p8" --key-id "$ASC_KEY_ID" --issuer "$ASC_ISSUER_ID" --wait --timeout 30m 2>&1 | grep -oE "^ *status: .*|[Ee]rror.*" | sort -u
  xcrun stapler staple -q "$dmg"
  spctl --assess --type open --context context:primary-signature "$dmg"
  mv "$dmg" "$out/$file"
  echo "готово: $out/$file ($(lipo -archs "$app/Contents/MacOS/DalyCinema"))"
}

# На компьютере нужны .NET SDK 10 и Rust; папка dalycinema-build в профиле — только для сборок. SRC — другая папка в ней: вторая сборка не мешает первой
windows() {
  local pc=${1:?кто соберёт: ops/apps.sh windows пользователь@компьютер} dir=dalycinema-build src=${SRC:-src}
  local names; names=(Cargo.toml Cargo.lock crates vendor locales apps/windows apps/web/public/stickers apps/web/public/upscale)
  [ -f rust-toolchain.toml ] && names+=(rust-toolchain.toml)
  [ -z "$(git status --porcelain -- "${names[@]}")" ] || echo "незакоммиченное в сборку не попадёт"
  # Каталог target остаётся: вторая сборка быстрее
  ssh "$pc" "powershell -NoProfile -Command \"New-Item -ItemType Directory -Force $dir | Out-Null; Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $dir/$src/apps, $dir/$src/crates, $dir/$src/vendor, $dir/$src/locales; New-Item -ItemType Directory -Force $dir/$src | Out-Null\""
  git archive --format=tar HEAD "${names[@]}" | ssh "$pc" "tar -xf - -C $dir/$src"
  ssh "$pc" "powershell -NoProfile -ExecutionPolicy Bypass -File $dir/$src/apps/windows/scripts/pack.ps1 -Build $build -Demo ${DEMO:-https://demo-cinema.daly.rest}"
  scp -q "$pc:$dir/$src/build/apps/DalyCinema-*-$build.exe" "$out/"
  echo "готово: $(ls "$out"/DalyCinema-*-"$build".exe)"
}

publish() {
  local host=${1:?кому: ops/apps.sh publish пользователь@сервер} dir=${2:-dalycinema} file mine
  # У обычных файлов за именем сразу цифра версии: apk шлема и телефона друг друга не вытесняют
  for mine in 'DalyCinema-[0-9].*\.apk' 'DalyCinema-Quest-.*\.apk' 'DalyCinema-[0-9].*\.dmg' 'DalyCinema-[0-9].*\.exe'; do
    file="$(ls "$out" | grep "^$mine$" | sort -V | tail -1)" || continue
    [ -n "$file" ] || continue
    "$root/ops/sign.sh" "$out/$file"
    ssh "$host" "cd $dir && docker compose --env-file .env exec -T app sh -c 'mkdir -p /data/apps && cat > /data/apps/$file.sig'" < "$out/$file.sig"
    # Имя файл получает, только когда дошёл целиком: недокачанное сайт не предложит
    ssh "$host" "cd $dir && docker compose --env-file .env exec -T app sh -c 'cat > /data/apps/.part && mv /data/apps/.part /data/apps/$file && ls -1 /data/apps | grep \"^$mine\$\" | sort -V | head -n -3 | while read old; do rm -f \"/data/apps/\$old\" \"/data/apps/\$old.sig\"; done'" < "$out/$file"
    echo "на сервере: $file"
  done
}

case "${1:-}" in android) android ;; quest) quest ;; mac) mac ;; windows) shift; windows "$@" ;; publish) shift; publish "$@" ;; *) sed -n '2,9p' "$0"; exit 1 ;; esac

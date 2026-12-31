#!/bin/bash
# Сборка для App Store и TestFlight: архив, подпись, по просьбе — загрузка в App Store Connect.
#   appstore.sh <ios|mac|tv|vision>                 — архив и подписанный файл, без загрузки
#   EXPORT=upload appstore.sh <ios|mac|tv|vision>   — то же и загрузка
#   EXPORT=archive appstore.sh <ios|mac|tv|vision>  — только архив, ключ не нужен (проверка сборки)
# Ключ API — ~/.appstoreconnect/private_keys/AuthKey_<ASC_KEY_ID>.p8 (роль Admin: сертификат распространения и профили выпускаются сами),
# номера — в ~/.appstoreconnect/dalycinema.env: ASC_KEY_ID, ASC_ISSUER_ID, ASC_TEAM_ID. В репозиторий ничего из этого не идёт.
# VERSION=1.0.0 — версия вместо записанной в project.yml, BUILD_NUMBER — номер вместо даты и времени,
# PUSH=1 — с правом на уведомления Apple (iPhone, iPad, Mac и Vision Pro): у идентификатора приложения должна быть включена возможность Push Notifications.
set -euo pipefail
cd "$(dirname "$0")/.."

case "${1:-}" in
  ios) scheme=DalyCinema-iOS platform=iOS ;;
  mac) scheme=DalyCinema-macOS platform=macOS ;;
  tv) scheme=DalyCinema-tvOS platform=tvOS ;;
  vision) scheme=DalyCinema-visionOS platform=visionOS ;;
  *) echo "платформа: ios, mac, tv или vision"; exit 1 ;;
esac
mode="${EXPORT:-local}"
case "$mode" in local) destination="export" ;; upload) destination="upload" ;; archive) ;; *) echo "EXPORT: local, upload или archive"; exit 1 ;; esac

if [ "$mode" != archive ]; then
  env_file="$HOME/.appstoreconnect/dalycinema.env"
  # Только номера ключа: в файле лежат и контакты, а их значения оболочка приняла бы за команды
  [ ! -f "$env_file" ] || eval "$(grep -E '^(export )?ASC_[A-Z_]+=[^ ]*$' "$env_file")"
  : "${ASC_KEY_ID:?нет ASC_KEY_ID (см. $env_file)}" "${ASC_ISSUER_ID:?нет ASC_ISSUER_ID (см. $env_file)}" "${ASC_TEAM_ID:?нет ASC_TEAM_ID (см. $env_file)}"
  key="$HOME/.appstoreconnect/private_keys/AuthKey_$ASC_KEY_ID.p8"
  [ -f "$key" ] || { echo "нет файла ключа в ~/.appstoreconnect/private_keys"; exit 1; }
fi

build="${BUILD_NUMBER:-$(date +%Y%m%d%H%M)}"
out="${OUT:-build/appstore}/$build-$platform"
archive="$out/DalyCinema.xcarchive"
mkdir -p "$out"

xcodegen generate -q
echo "$platform, сборка $build: архив"
# Архив без подписи: подписывает экспорт. Так не нужны ни профиль разработки, ни устройства в команде
xcodebuild -project DalyCinema.xcodeproj -scheme "$scheme" -configuration Release -destination "generic/platform=$platform" \
  -archivePath "$archive" -derivedDataPath "${OUT:-build/appstore}/derived" \
  CURRENT_PROJECT_VERSION="$build" ${VERSION:+MARKETING_VERSION="$VERSION"} CODE_SIGNING_ALLOWED=NO archive > "$out/archive.log" 2>&1 \
  || { grep -E "error:|ARCHIVE FAILED" "$out/archive.log" | sort -u | head -20; echo "весь вывод: $out/archive.log"; exit 1; }

# Права экспорт берёт из подписи в архиве, поэтому ставим её временную
app="$archive/Products/Applications/DalyCinema.app"
rights="$out/rights.entitlements"
# Команду в имя общей папки обычно подставляет Xcode, а здесь подписывает не он
if [ "$platform" = macOS ]; then sed "s/\$(TeamIdentifierPrefix)/${ASC_TEAM_ID:-TEAM}./" macOS/DalyCinema.entitlements > "$rights"; else plutil -create xml1 "$rights"; fi
if [ "${PUSH:-}" = 1 ] && [ "$platform" != tvOS ]; then
  name=aps-environment; [ "$platform" != macOS ] || name=com.apple.developer.aps-environment
  plutil -insert "${name//./\\.}" -string production "$rights"
fi
if [ "$platform" = tvOS ]; then
  # Верхняя полка — отдельная программа: вход приложение передаёт ей через общую связку ключей
  shelf="$app/PlugIns/DalyCinemaTopShelf.appex"
  [ -d "$shelf" ] || { echo "в архиве нет верхней полки"; exit 1; }
  plutil -insert keychain-access-groups -json "[\"${ASC_TEAM_ID:-TEAM}.rest.daly.cinema\"]" "$rights"
  codesign --force --sign - --entitlements "$rights" "$shelf" 2>/dev/null
fi
if [ "$platform" = macOS ]; then
  helper="$app/Contents/Helpers/dalycinema-agent"
  [ -f "$helper" ] || { grep "warning: приложение собрано без" "$out/archive.log" | sort -u; echo "в архиве нет домашнего агента"; exit 1; }
  # Приложение ставится и на Mac с Intel: помощник без этой части там не запустится
  for arch in $(lipo -archs "$app/Contents/MacOS/DalyCinema"); do
    lipo "$helper" -verify_arch "$arch" || { echo "домашний агент собран без $arch: rustup target add ${arch/arm64/aarch64}-apple-darwin"; exit 1; }
  done
  # Без inherit песочница не пустит помощника, и проверка App Store отклонит пакет
  codesign -d --entitlements - --xml "$helper" 2>/dev/null | grep -q com.apple.security.inherit || { echo "помощник подписан без своих прав (scripts/agent.sh)"; exit 1; }
fi
# Из App Store приложение обновляет сам App Store: своей службы обновления в пакете быть не должно (DC_SELF_UPDATE)
[ -z "$(find "$archive" -name 'DalyCinemaUpdater*')" ] || { echo "в архиве служба обновления: она только для dmg"; exit 1; }
flags=(); [ "$platform" != macOS ] || flags=(--options runtime)
codesign --force --sign - ${flags[@]+"${flags[@]}"} --entitlements "$rights" "$app" 2>/dev/null
codesign --verify --strict --deep "$app"
[ "$mode" != archive ] || { echo "Готово, без подписи App Store: $archive"; exit 0; }

cat > "$out/ExportOptions.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>method</key><string>app-store-connect</string>
  <key>destination</key><string>$destination</string>
  <key>teamID</key><string>$ASC_TEAM_ID</string>
  <key>signingStyle</key><string>automatic</string>
  <key>manageAppVersionAndBuildNumber</key><false/>
  <key>uploadSymbols</key><true/>
</dict>
</plist>
PLIST
echo "$platform, сборка $build: подпись$([ "$destination" = export ] || echo " и загрузка")"
# Полный вывод не сохраняем: в нём путь и номера ключа
xcodebuild -exportArchive -archivePath "$archive" -exportPath "$out" -exportOptionsPlist "$out/ExportOptions.plist" \
  -allowProvisioningUpdates -authenticationKeyPath "$key" -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID" 2>&1 \
  | grep -E "error:|Upload|EXPORT (SUCCEEDED|FAILED)"
if [ "$destination" = export ]; then echo "Готово, не загружено: $out"; else echo "Загружено: сборка $build появится в App Store Connect через 10–30 минут"; fi

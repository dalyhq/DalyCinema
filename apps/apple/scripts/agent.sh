#!/bin/bash
# Собирает домашнего агента (crates/agent) и кладёт его в DalyCinema.app/Contents/Helpers.
# Вызывает Xcode при сборке приложения для Mac. Сеть не нужна: зависимости берутся из кэша cargo.
# Нет Rust или зависимостей — предупреждение, приложение собирается без агента и само скажет об этом.
# DALYCINEMA_AGENT=<файл> — положить готовый файл вместо сборки (подделка для проверок).
set -euo pipefail

root="$(cd "$SRCROOT/../.." && pwd)"
out="$TARGET_BUILD_DIR/$CONTENTS_FOLDER_PATH/Helpers/dalycinema-agent"
rm -f "$out"
without() { echo "warning: приложение собрано без домашнего агента: $1"; exit 0; }

# Xcode запускает скрипты без PATH человека, а в его собственном clang не знает, где SDK
PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"

built=()
if [ -n "${DALYCINEMA_AGENT:-}" ]; then
  built=("$DALYCINEMA_AGENT")
else
  [ -f "$root/crates/agent/Cargo.toml" ] || without "нет crates/agent"
  command -v cargo >/dev/null || without "не найден Rust (https://rustup.rs)"
  # Своя среда: переменные Xcode сбили бы сборку под Mac. Своя папка: не ждём другие сборки cargo
  run() { env -i HOME="$HOME" PATH="$PATH" DEVELOPER_DIR="$DEVELOPER_DIR" MACOSX_DEPLOYMENT_TARGET="$MACOSX_DEPLOYMENT_TARGET" CARGO_TARGET_DIR="$OBJROOT/agent" \
    RUSTFLAGS="--remap-path-prefix=$HOME=~" \
    ${CARGO_HOME:+CARGO_HOME="$CARGO_HOME"} ${RUSTUP_HOME:+RUSTUP_HOME="$RUSTUP_HOME"} ${CARGO_BUILD_JOBS:+CARGO_BUILD_JOBS="$CARGO_BUILD_JOBS"} "$@"; }
  cd "$root"
  run cargo metadata --offline --locked --format-version 1 >/dev/null 2>&1 || without "зависимости не загружены, выполните cargo fetch"

  profile=debug flags=()
  [ "$CONFIGURATION" = Debug ] || { profile=release; flags=(--release); }
  sysroot="$(run rustc --print sysroot)"
  for arch in $ARCHS; do
    target="${arch/arm64/aarch64}-apple-darwin"
    if [ ! -d "$sysroot/lib/rustlib/$target/lib" ]; then
      echo "warning: домашний агент собран без $arch: нет цели $target (rustup target add $target)"
      continue
    fi
    run cargo build --offline --locked -p dalycinema-agent --target "$target" ${flags[@]+"${flags[@]}"}
    built+=("$OBJROOT/agent/$target/$profile/dalycinema-agent")
  done
  [ ${#built[@]} -gt 0 ] || without "нет ни одной подходящей цели Rust"
fi

mkdir -p "$(dirname "$out")"
if [ ${#built[@]} -gt 1 ]; then lipo -create "${built[@]}" -output "$out"; else cp "${built[0]}" "$out"; fi
chmod 755 "$out"
# Своих прав у помощника нет: живёт в песочнице приложения
sign=""
if [ "${CODE_SIGNING_ALLOWED:-YES}" != NO ]; then sign="${EXPANDED_CODE_SIGN_IDENTITY:-}"; fi
# Архив для App Store собирается без подписи, но права помощника экспорт возьмёт отсюда. Обычной сборке без подписи
# они вредны: у приложения нет песочницы, и унаследовать нечего — система не даст помощнику запуститься
if [ -z "$sign" ] && [ "${ACTION:-}" = install ]; then sign="-"; fi
if [ -n "$sign" ]; then
  codesign --force --sign "$sign" --identifier "$PRODUCT_BUNDLE_IDENTIFIER.agent" --options runtime \
    --entitlements "$SRCROOT/macOS/Agent/Agent.entitlements" ${OTHER_CODE_SIGN_FLAGS:-} "$out"
fi

#!/bin/bash
# Подпись файла выпуска: рядом появляется <файл>.sig. Её сверяет приложение для Windows, прежде чем обновить себя.
#   ops/sign.sh файл…      — подписать
#   ops/sign.sh --public   — открытый ключ: он лежит в apps/windows/Core/release-key.pem
# Ключ — тот же, что у выпусков Android: ~/.android/dalycinema-keystore.properties. На диск он не распаковывается.
set -euo pipefail
props="$HOME/.android/dalycinema-keystore.properties"
[ -f "$props" ] || { echo "нет ключа выпуска: $props" >&2; exit 1; }
of() { sed -n "s/^$1 *= *//p" "$props"; }
store="$(of storeFile)"; [ -f "$store" ] || store="$HOME/.android/$(basename "$store")"
export DC_KEY_PASSWORD; DC_KEY_PASSWORD="$(of storePassword)"
key() { openssl pkcs12 -in "$store" -nocerts -nodes -passin env:DC_KEY_PASSWORD 2>/dev/null | openssl pkey; }
root="$(cd "$(dirname "$0")/.." && pwd)"; public="$root/apps/windows/Core/release-key.pem"
if [ "${1:-}" = --public ]; then key | openssl pkey -pubout; exit; fi
for file in "$@"; do
  # Подписаны имя и сумма: старый файл за новый не выдать
  text="$(basename "$file")"$'\n'"$(shasum -a 256 "$file" | cut -d' ' -f1)"
  printf %s "$text" | openssl dgst -sha256 -sign <(key) | openssl base64 -A > "$file.sig"
  printf %s "$text" | openssl dgst -sha256 -verify "$public" -signature <(openssl base64 -d -A -in "$file.sig") > /dev/null || { rm "$file.sig"; echo "подпись не сходится с $public: приложения её не примут" >&2; exit 1; }
done

#!/bin/bash
# Подделка домашнего агента для проверок: тот же договор --stdio, но без сети. Поведение задаёт токен.
# Рядом с собой пишет, с чем её запустили: по этим файлам тест видит аргументы, среду и число запусков.
here="$(cd "$(dirname "$0")" && pwd)"
echo "$*" >>"$here/args"
env >>"$here/env"
IFS= read -r config
printf '%s\n' "$config" >>"$here/config"
mode="$(sed -E 's/.*"token":"([^"]*)".*/\1/' <<<"$config")"
say() { printf '%s\n' "$1"; }
state() { say "{\"type\":\"state\",\"state\":\"$1\",\"reason\":$2,\"server\":\"x\"}"; }

state connecting null
case "$mode" in
  crash) exit 1 ;;
  slow) trap 'sleep 0.5; echo gone >>"$here/args"' EXIT ;;
  once) [ "$(wc -l <"$here/args")" -gt 1 ] || exit 1 ;;
  refused) state refused '"bad_token"' ;;
  deaf) trap '' TERM; state online null; while :; do sleep 1; done ;;
esac
if [ "$mode" != refused ]; then
  state online null
  say 'не JSON'
  say '{"type":"новое","x":1}'
  say '{"type":"request","source":"Северная полка","host":"shelf.example","ok":true}'
fi
while IFS= read -r line; do
  case "$line" in *'"stop"'*) echo stop >>"$here/end"; exit 0 ;; esac
done
echo eof >>"$here/end"

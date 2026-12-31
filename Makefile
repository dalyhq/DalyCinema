.DEFAULT_GOAL := help
SHELL := /bin/bash
COMPOSE_LOCAL := docker compose -f infra/docker-compose.local.yml

help: ## показать команды
	@grep -E '^[a-zA-Z_-]+:.*?## ' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-10s\033[0m %s\n", $$1, $$2}'

.env: ## создать .env для разработки со случайными секретами
	@umask 077; { \
	  echo "DALYCINEMA_DATABASE_URL=postgres://dalycinema:dalycinema@localhost:5500/dalycinema"; \
	  echo "DALYCINEMA_PUBLIC_URL=http://localhost:3500"; \
	  echo "DALYCINEMA_LISTEN=127.0.0.1:8500"; \
	  echo "DALYCINEMA_SECRET_KEY=$$(openssl rand -hex 32)"; \
	  echo "DALYCINEMA_ADMIN_PASSWORD=$$(openssl rand -hex 24)"; \
	  echo "DALYCINEMA_DATA_DIR=data"; \
	  echo "DALYCINEMA_MEDIA_ROOTS=media"; } > .env; mkdir -p media data
	@echo "Создан .env; пароль администратора — в DALYCINEMA_ADMIN_PASSWORD"

up: ## поднять Postgres
	$(COMPOSE_LOCAL) up -d --wait

down: ## остановить Postgres
	$(COMPOSE_LOCAL) down

server: .env ## сервер на :8500
	set -a; . ./.env; set +a; cargo run -p dalycinema-server

web: ## веб-интерфейс на :3500, /api идёт на :8500
	cd apps/web && bun install && bun run dev

demo: ## собрать демо-медиатеку в media/ (вымышленные тайтлы, нужны ffmpeg и сеть)
	node tools/demo-media.mjs

check: ## формат кода, линтеры, типы и тесты
	cargo fmt --all --check
	python3 tools/version.py --check
	infra/dokploy/build.sh --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace
	cd apps/web && bun run lint && bun run typecheck && bun test
	$(MAKE) languages

languages: ## проверить словари всех языков
	python3 tools/check-docs.py
	cd apps/web && bun run i18n-check
	python3 apps/apple/scripts/words.py
	python3 tools/phrases.py

check-api: ## пройти все маршруты запущенного сервера на демо-медиатеке
	node tools/check-api.mjs

image: ## образ docker с сервером и интерфейсом
	docker build -f infra/Dockerfile -t dalycinema:latest .

# Где лежит репозиторий DalyHub: `make hub-sync HUB=/путь/к/DalyHub`
HUB ?= ../Daly/DalyHub
hub-sync: ## обновить копию общих крейтов DalyHub в vendor/dalyhub
	@test -d "$(HUB)/crates/protocol" || { echo "Нет $(HUB)/crates/protocol: укажите HUB=/путь/к/DalyHub"; exit 1; }
	@for crate in protocol agent; do \
	  if [ -d "$(HUB)/crates/$$crate" ]; then \
	    rsync -a --delete --exclude target "$(HUB)/crates/$$crate/" "vendor/dalyhub/$$crate/" && echo "vendor/dalyhub/$$crate"; \
	  fi; \
	done

android: ## собрать приложение для Android и проверить его логику
	cd apps/android && ./gradlew :core:test :app:assembleHandsetDebug :app:assembleQuestDebug

apple: ## собрать проект Xcode для iPhone, iPad, Mac, Apple TV и Vision Pro
	cd apps/apple && xcodegen generate
.PHONY: languages help up down server web demo check check-api image hub-sync android apple

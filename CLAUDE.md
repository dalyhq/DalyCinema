# DalyCinema

Self-hosted кинотеатр. Интерфейс, комментарии и документация — по-русски, с буквой «ё».

- Решения — `docs/decisions.md`, соглашения — `docs/conventions.ru.md`, устройство — `docs/architecture.md`.
- Контракт API — `apps/web/app/api/types.ts`: меняется вместе с сервером и моделями Swift в одном коммите.
- Дизайн — направление А «Темнота»: `design/directions/a`. Удобство важнее эксперимента, образцы — Netflix, Apple TV,
  Crunchyroll, Jellyfin. Без градиентных украшений.
- Команды — `make`. Веб 3500, API 8500, Postgres 5500.
- Готово — значит проверено вживую: `make check`, `make check-api`, снимки телефона и компьютера.
- `.env`, `media/`, `data/` не коммитить и не выводить. В фикстурах — только вымышленные тайтлы и люди.

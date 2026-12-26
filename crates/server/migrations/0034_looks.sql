-- Что внутри раздач на самом деле. Файлов .torrent и ссылок здесь нет: в них бывает личный ключ того, кто их получил
CREATE TABLE looks (
    info_hash text PRIMARY KEY,
    facts jsonb NOT NULL,
    looked_at timestamptz NOT NULL DEFAULT now()
);
-- Строка выдачи источника (отпечаток источника, названия и размера) → раздача: при следующем поиске всё известно сразу
CREATE TABLE look_links (
    key text PRIMARY KEY,
    indexer uuid NOT NULL,
    info_hash text,
    said jsonb,
    -- Когда за раздачей ходили к источнику: у него есть предел в сутки
    asked_at timestamptz,
    -- Не вышло: до следующей попытки не спрашиваем
    failed_at timestamptz,
    seen_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX look_links_asked ON look_links (indexer, asked_at);

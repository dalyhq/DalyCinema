-- Источник — это адрес поиска и правила разбора ответа: Torznab, лента RSS, JSON или обычная страница.
ALTER TABLE indexers ADD COLUMN kind text NOT NULL DEFAULT 'torznab' CHECK (kind IN ('torznab', 'rss', 'json', 'html'));
ALTER TABLE indexers ADD COLUMN config jsonb;
-- Секрет, как и api_key: наружу не отдаётся
ALTER TABLE indexers ADD COLUMN cookie text;

-- Плагины: счёт вызовов, отдых после сбоев, прежние версии и дела по расписанию.
ALTER TABLE plugins
    -- Договор, по которому он собран
    ADD COLUMN abi int NOT NULL DEFAULT 1,
    ADD COLUMN calls bigint NOT NULL DEFAULT 0,
    ADD COLUMN failures bigint NOT NULL DEFAULT 0,
    ADD COLUMN total_ms bigint NOT NULL DEFAULT 0,
    ADD COLUMN last_ms int,
    -- Последняя ошибка — просьба войти, а сам плагин входить не умеет
    ADD COLUMN needs_login boolean NOT NULL DEFAULT false,
    -- Сбоил подряд: до этого времени сервер его не зовёт
    ADD COLUMN resting_until timestamptz,
    ADD COLUMN auto_update boolean NOT NULL DEFAULT false,
    ADD COLUMN installed_at timestamptz NOT NULL DEFAULT now(),
    -- Версия, которая сама поставиться не смогла: второй раз её пробует только человек
    ADD COLUMN refused text;
UPDATE plugins SET installed_at = created_at;

CREATE TABLE plugin_versions (
    plugin_id uuid NOT NULL REFERENCES plugins ON DELETE CASCADE,
    about jsonb NOT NULL,
    abi int NOT NULL,
    wasm bytea NOT NULL,
    sha256 text NOT NULL,
    installed_at timestamptz NOT NULL,
    PRIMARY KEY (plugin_id, sha256)
);
ALTER TABLE plugin_versions ALTER COLUMN wasm SET STORAGE EXTERNAL;

CREATE TABLE plugin_ticks (
    plugin_id uuid NOT NULL REFERENCES plugins ON DELETE CASCADE,
    key text NOT NULL,
    last_at timestamptz NOT NULL DEFAULT now(),
    last_ms int NOT NULL DEFAULT 0,
    error text,
    PRIMARY KEY (plugin_id, key)
);

-- Последние удачные ответы источника: по ним видно, сколько его имеет смысл ждать.
ALTER TABLE indexers ADD COLUMN recent_ms int[] NOT NULL DEFAULT '{}';

-- Номера у поставщиков-плагинов: {"plugin:wikidata": "Q1"}. Поле → кто его заполнил. Оценки с разных мест.
ALTER TABLE titles
    ADD COLUMN external_ids jsonb NOT NULL DEFAULT '{}',
    ADD COLUMN sources jsonb NOT NULL DEFAULT '{}',
    ADD COLUMN ratings jsonb NOT NULL DEFAULT '[]';
CREATE INDEX ON titles USING gin (external_ids jsonb_path_ops);

-- Номера поставщиков-плагинов бывают любыми, а в ответах сервера номер — число: по нему отсюда узнаётся настоящий.
CREATE TABLE plugin_ids (
    id bigint PRIMARY KEY,
    provider text NOT NULL,
    ext text NOT NULL,
    at timestamptz NOT NULL DEFAULT now()
);
-- Когда о человеке в последний раз спрашивали поставщика
ALTER TABLE people ADD COLUMN asked_at timestamptz;

-- Отметки от плагина: слабее своих
ALTER TABLE markers DROP CONSTRAINT markers_source_check,
    ADD CONSTRAINT markers_source_check CHECK (source IN ('chapters', 'audio', 'black', 'manual', 'plugin'));

-- Значки и снимки: номер — сумма содержимого, а у картинок из чужих каталогов — адреса
CREATE TABLE plugin_art (
    id text PRIMARY KEY,
    source text,
    kind text,
    data bytea,
    failed_at timestamptz,
    at timestamptz NOT NULL DEFAULT now()
);

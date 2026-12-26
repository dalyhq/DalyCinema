-- Плагин — файл WebAssembly. Он лежит в базе, поэтому попадает в её копию вместе с настройками.
CREATE TABLE plugins (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    key text NOT NULL UNIQUE,
    -- Описание, которое плагин дал о себе сам
    about jsonb NOT NULL,
    wasm bytea NOT NULL,
    sha256 text NOT NULL,
    enabled boolean NOT NULL DEFAULT false,
    -- Пускать ли его в домашнюю сеть
    home boolean NOT NULL DEFAULT false,
    settings jsonb NOT NULL DEFAULT '{}',
    -- Зашифрованы ключом сервера: настройки вида secret и cookie сайтов
    secrets text,
    cookies text,
    last_error text,
    last_ok_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);
-- Модуль уже сжат настолько, насколько имеет смысл: сжатие только замедлило бы чтение
ALTER TABLE plugins ALTER COLUMN wasm SET STORAGE EXTERNAL;

CREATE TABLE plugin_store (
    plugin_id uuid NOT NULL REFERENCES plugins ON DELETE CASCADE,
    key text NOT NULL,
    value text NOT NULL,
    PRIMARY KEY (plugin_id, key)
);

CREATE TABLE plugin_log (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    plugin_id uuid NOT NULL REFERENCES plugins ON DELETE CASCADE,
    at timestamptz NOT NULL DEFAULT now(),
    level text NOT NULL CHECK (level IN ('info', 'warn', 'error')),
    text text NOT NULL
);
CREATE INDEX ON plugin_log (plugin_id, id DESC);

CREATE TABLE plugin_catalogs (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    url text NOT NULL UNIQUE,
    name text NOT NULL,
    data jsonb NOT NULL,
    error text,
    fetched_at timestamptz NOT NULL DEFAULT now()
);

-- Плагин-источник — такой же источник: порядок, паузы и статистика у него общие со всеми.
ALTER TABLE indexers DROP CONSTRAINT indexers_kind_check;
ALTER TABLE indexers ADD CONSTRAINT indexers_kind_check CHECK (kind IN ('torznab', 'rss', 'json', 'html', 'plugin'));
ALTER TABLE indexers ADD COLUMN plugin_id uuid UNIQUE REFERENCES plugins ON DELETE CASCADE;
ALTER TABLE indexers ADD CONSTRAINT indexers_plugin CHECK ((kind = 'plugin') = (plugin_id IS NOT NULL));
-- Вход по форме. Зашифрованы ключом сервера
ALTER TABLE indexers ADD COLUMN username text;
ALTER TABLE indexers ADD COLUMN password text;
ALTER TABLE indexers ADD COLUMN session text;

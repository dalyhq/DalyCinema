-- ─── Слежение: сервер сам находит вышедшее и берёт лучшую раздачу ───

-- Чего ждать от раздачи: качество, озвучка, размер
CREATE TABLE profiles (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    name text NOT NULL UNIQUE,
    is_default boolean NOT NULL DEFAULT false,
    rules jsonb NOT NULL DEFAULT '{}'
);
CREATE UNIQUE INDEX profiles_default ON profiles (is_default) WHERE is_default;
INSERT INTO profiles (name, is_default, rules)
VALUES ('Обычный', true, '{"heights": [1080, 720], "upgradeTo": 1080, "langs": ["ru"], "minSeeders": 1, "maxGbPerHour": 10}');

CREATE TABLE follows (
    title_id uuid PRIMARY KEY REFERENCES titles ON DELETE CASCADE,
    mode text NOT NULL CHECK (mode IN ('all', 'future', 'missing', 'season')),
    -- У режима season — что нужно; у остальных — сезоны в придачу (их попросили заявкой)
    seasons int[] NOT NULL DEFAULT '{}',
    action text NOT NULL CHECK (action IN ('download', 'watch')),
    -- Пусто — профиль по умолчанию
    profile_id uuid REFERENCES profiles ON DELETE SET NULL,
    user_id uuid REFERENCES users ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    checked_at timestamptz,
    next_at timestamptz NOT NULL DEFAULT now(),
    last_result text
);
CREATE INDEX follows_next ON follows (next_at);

-- Что взяло слежение. По этой записи видно, какие файлы его: только их оно и вправе заменить
CREATE TABLE grabs (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    info_hash text NOT NULL,
    release text NOT NULL,
    size_bytes bigint NOT NULL DEFAULT 0,
    indexer text NOT NULL,
    at timestamptz NOT NULL DEFAULT now(),
    -- Файлы прочитаны, обещанное сошлось, прежние версии заменены
    checked_at timestamptz
);
CREATE INDEX grabs_title ON grabs (title_id);
CREATE INDEX grabs_open ON grabs (at) WHERE checked_at IS NULL;
ALTER TABLE downloads ADD COLUMN grab_id uuid REFERENCES grabs ON DELETE SET NULL;
-- Когда скачанного в последний раз стало больше: по этому узнаём застрявшую раздачу
ALTER TABLE downloads ADD COLUMN progress_at timestamptz NOT NULL DEFAULT now();
ALTER TABLE files ADD COLUMN grab_id uuid REFERENCES grabs ON DELETE SET NULL;
CREATE INDEX files_grab ON files (grab_id) WHERE grab_id IS NOT NULL;

CREATE TABLE blocklist (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    info_hash text NOT NULL UNIQUE,
    name text NOT NULL,
    size_bytes bigint NOT NULL DEFAULT 0,
    title_id uuid REFERENCES titles ON DELETE SET NULL,
    reason text NOT NULL,
    at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE history (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    at timestamptz NOT NULL DEFAULT now(),
    kind text NOT NULL CHECK (kind IN ('found', 'taken', 'failed', 'upgraded', 'blocked')),
    title_id uuid REFERENCES titles ON DELETE SET NULL,
    title text NOT NULL,
    release text NOT NULL,
    indexer text NOT NULL DEFAULT '',
    reason text NOT NULL,
    -- Одно и то же при каждой проверке — одна строка
    tries int NOT NULL DEFAULT 1
);
CREATE INDEX history_at ON history (at DESC);
CREATE INDEX history_title ON history (title_id, at DESC);

CREATE TABLE requests (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    -- Пусто — тайтл целиком
    seasons int[] NOT NULL DEFAULT '{}',
    note text,
    state text NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'approved', 'declined', 'available')),
    reason text,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (title_id, user_id)
);
CREATE INDEX requests_user ON requests (user_id);

-- День выхода фильма: по нему он попадает в календарь и начинается поиск
ALTER TABLE titles ADD COLUMN release_date date;
CREATE INDEX episodes_aired ON episodes (air_date) WHERE air_date IS NOT NULL;

-- ─── Источники: важность, статистика, отдых после отказов ───
ALTER TABLE indexers ADD COLUMN priority int NOT NULL DEFAULT 25 CHECK (priority BETWEEN 1 AND 50);
ALTER TABLE indexers ADD COLUMN searches int NOT NULL DEFAULT 0;
ALTER TABLE indexers ADD COLUMN failures int NOT NULL DEFAULT 0;
-- Сумма по удачным поискам
ALTER TABLE indexers ADD COLUMN total_ms bigint NOT NULL DEFAULT 0;
ALTER TABLE indexers ADD COLUMN taken int NOT NULL DEFAULT 0;
-- Отказов подряд
ALTER TABLE indexers ADD COLUMN streak int NOT NULL DEFAULT 0;
ALTER TABLE indexers ADD COLUMN paused_until timestamptz;

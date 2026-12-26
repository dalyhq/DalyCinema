-- Люди: приглашения, наборы доступа, пределы, блокировка и срок. Рядом — журнал действий, ключи API и расписание.

ALTER TABLE users ADD COLUMN blocked_at timestamptz;
-- До какого времени открыт доступ; NULL — бессрочно
ALTER TABLE users ADD COLUMN access_until timestamptz;
-- Чего в пределах нет, то не ограничено
ALTER TABLE users ADD COLUMN limits jsonb NOT NULL DEFAULT '{}';
-- Видят только администраторы
ALTER TABLE users ADD COLUMN note text;
ALTER TABLE users ADD COLUMN invited_by uuid REFERENCES users ON DELETE SET NULL;

-- Заготовка доступа: применяется один раз, дальше человек живёт сам
CREATE TABLE presets (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    name text NOT NULL,
    -- Прав администратора ни набор, ни приглашение не дают
    roles text[] NOT NULL DEFAULT '{}' CHECK (NOT 'admin' = ANY (roles)),
    library_ids uuid[],
    max_age int,
    limits jsonb NOT NULL DEFAULT '{}',
    builtin boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX presets_name ON presets (lower(name));
INSERT INTO presets (name, roles, max_age, limits, builtin) VALUES
    ('Семья', '{viewer}', NULL, '{"autoApprove": true}', true),
    ('Гость', '{viewer}', NULL, '{"streams": 1, "height": 1080, "requestsPerWeek": 3}', true),
    ('Ребёнок', '{viewer}', 12, '{"streams": 1, "requestsPerWeek": 3}', true);

CREATE TABLE invites (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    code_hash bytea NOT NULL UNIQUE,
    name text,
    roles text[] NOT NULL CHECK (NOT 'admin' = ANY (roles)),
    library_ids uuid[],
    max_age int,
    limits jsonb NOT NULL DEFAULT '{}',
    access_days int,
    -- NULL — сколько угодно раз
    uses int CHECK (uses > 0),
    used int NOT NULL DEFAULT 0 CHECK (uses IS NULL OR used <= uses),
    expires_at timestamptz,
    created_by uuid REFERENCES users ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE invite_people (
    invite_id uuid NOT NULL REFERENCES invites ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (invite_id, user_id)
);

-- Счёт для пределов. Он отдельно от заявок и загрузок: удалённая строка списка предела не возвращает
CREATE TABLE asked (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX asked_recent ON asked (user_id, at DESC);
INSERT INTO asked (user_id, title_id, at) SELECT user_id, title_id, created_at FROM requests;

CREATE TABLE kept (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    info_hash text NOT NULL,
    bytes bigint NOT NULL,
    at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, info_hash)
);
INSERT INTO kept (user_id, info_hash, bytes, at) SELECT user_id, info_hash, size_bytes, added_at FROM downloads WHERE keep AND user_id IS NOT NULL;

-- Что делали администраторы. Фразу на языке читающего сервер складывает при выдаче
CREATE TABLE audit (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    at timestamptz NOT NULL DEFAULT now(),
    user_id uuid REFERENCES users ON DELETE SET NULL,
    -- Человека могли удалить, а запись остаётся
    user_name text NOT NULL,
    -- Название ключа API, если действовал он
    via text,
    kind text NOT NULL,
    target text,
    -- Над кем или чем: по этому ищется история одного человека
    target_id uuid,
    changes jsonb NOT NULL DEFAULT '[]'
);
CREATE INDEX audit_at ON audit (at DESC, id DESC);
CREATE INDEX audit_target ON audit (target_id);

CREATE TABLE api_keys (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    name text NOT NULL,
    key_hash bytea NOT NULL UNIQUE,
    scopes text[] NOT NULL CHECK (scopes <> '{}' AND scopes <@ '{read,library,admin}'),
    -- Ключ действует, пока его создатель — администратор
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz
);

-- Когда регулярное дело выполнялось в прошлый раз: переживает перезапуск
CREATE TABLE schedule (
    key text PRIMARY KEY,
    last_at timestamptz NOT NULL,
    last_ms bigint NOT NULL,
    last_error text
);

-- Активность за две недели считается для всех сразу
CREATE INDEX watch_log_started ON watch_log (started_at);

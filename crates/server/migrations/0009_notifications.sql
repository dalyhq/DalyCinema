-- Уведомления и вебхуки. Хранятся вид и данные: фразу на языке человека сервер складывает при выдаче.

CREATE TABLE notifications (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    kind text NOT NULL CHECK (kind IN ('episode', 'available', 'request', 'approved', 'declined', 'problem')),
    title_id uuid REFERENCES titles ON DELETE CASCADE,
    data jsonb NOT NULL DEFAULT '{}',
    -- Одна беда — одно уведомление, пока она не пройдёт
    key text,
    at timestamptz NOT NULL DEFAULT now(),
    read boolean NOT NULL DEFAULT false,
    UNIQUE (user_id, key)
);
CREATE INDEX notifications_recent ON notifications (user_id, at DESC);

-- О появлении серии сообщается один раз. То, что уже есть, новостью не считается
ALTER TABLE episodes ADD COLUMN announced boolean NOT NULL DEFAULT false;
UPDATE episodes e SET announced = true
WHERE EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id WHERE fe.episode_id = e.id AND f.kind = 'video');
CREATE INDEX episodes_unannounced ON episodes (id) WHERE NOT announced;

CREATE TABLE webhooks (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    name text NOT NULL,
    -- Секрет: в нём ключ бота или канала
    url text NOT NULL,
    format text NOT NULL CHECK (format IN ('json', 'discord', 'telegram')),
    chat_id text,
    events text[] NOT NULL DEFAULT '{}',
    enabled boolean NOT NULL DEFAULT true,
    last_error text,
    created_at timestamptz NOT NULL DEFAULT now()
);

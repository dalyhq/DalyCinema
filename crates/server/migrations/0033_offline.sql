-- Копии для просмотра без сети: что просило устройство и готово ли это.
CREATE TABLE offline (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    -- Устройство — это вход: вышли или вход отозвали — и отдавать больше нечего
    session_id uuid NOT NULL REFERENCES sessions ON DELETE CASCADE,
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    episode_id uuid REFERENCES episodes ON DELETE CASCADE,
    file_id uuid NOT NULL REFERENCES files ON DELETE CASCADE,
    -- Имя приготовленного файла: одинаковые просьбы готовятся один раз. Пусто — отдаётся сам исходник
    key text,
    -- Из чего готовить: возможности устройства, качество, озвучка
    ask jsonb NOT NULL,
    ready boolean NOT NULL DEFAULT false,
    -- Пока не готово — оценка
    size_bytes bigint NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    used_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE NULLS NOT DISTINCT (session_id, title_id, episode_id)
);
CREATE INDEX offline_key ON offline (key);

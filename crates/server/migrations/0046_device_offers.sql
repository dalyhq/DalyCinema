-- Пропуск для нового устройства: сайт показывает его QR-кодом, приложение считывает и сразу входит. Годится один раз.
CREATE TABLE device_offers (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    key_hash bytea NOT NULL UNIQUE,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    -- Кто вошёл: сайт говорит об этом тому, кто показывал код
    session_id uuid REFERENCES sessions ON DELETE CASCADE,
    taken boolean NOT NULL DEFAULT false,
    expires_at timestamptz NOT NULL
);

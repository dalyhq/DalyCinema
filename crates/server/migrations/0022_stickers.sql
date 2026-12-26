-- Стикеры и мемы, которые бросают на экран при совместном просмотре. Картинка и звук лежат здесь же: они малы и попадают в копию сами
CREATE TABLE stickers (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    name text NOT NULL,
    mime text NOT NULL,
    image bytea NOT NULL,
    width integer NOT NULL,
    height integer NOT NULL,
    sound bytea,
    -- Меняется со звуком: адрес звука хранится в браузере навсегда
    sound_id uuid,
    added_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX stickers_user ON stickers (user_id, added_at DESC);

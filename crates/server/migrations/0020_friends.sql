-- Друзья. Дружба взаимна: две строки, у каждого своя. `shared` — о ней знает и провайдер входа, тогда он и главный:
-- пропала у него — пропадёт здесь.

CREATE TABLE friendships (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    friend_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    shared boolean NOT NULL DEFAULT false,
    since timestamptz NOT NULL DEFAULT now(),
    -- Когда строка появилась здесь: ответ провайдера, спрошенный раньше, её не отменяет
    added_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, friend_id),
    CHECK (user_id <> friend_id)
);

CREATE TABLE friend_requests (
    from_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    to_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    -- Отказ видит только отказавший: у просившего запрос так и остаётся без ответа
    declined boolean NOT NULL DEFAULT false,
    shared boolean NOT NULL DEFAULT false,
    -- Получателю уже сказали
    told boolean NOT NULL DEFAULT false,
    since timestamptz NOT NULL DEFAULT now(),
    added_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (from_id, to_id),
    CHECK (from_id <> to_id)
);
CREATE INDEX friend_requests_to ON friend_requests (to_id);

-- Друзья с провайдера, которых на этом сервере нет: список целиком повторяет его ответ
CREATE TABLE outside_friends (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    subject text NOT NULL,
    name text NOT NULL,
    avatar_url text,
    relation text NOT NULL CHECK (relation IN ('friend', 'incoming', 'outgoing')),
    since timestamptz NOT NULL,
    UNIQUE (user_id, subject)
);

ALTER TABLE notifications DROP CONSTRAINT notifications_kind_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_kind_check
    CHECK (kind IN ('episode', 'available', 'request', 'approved', 'declined', 'problem', 'friend', 'invite', 'advice'));

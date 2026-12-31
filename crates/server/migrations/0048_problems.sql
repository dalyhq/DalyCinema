-- Сообщения людей о том, что в программе что-то не работает. Разработчикам уходит только `outgoing` — текст без личного
CREATE TABLE problems (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    -- Как написал человек: видит только администратор
    text text NOT NULL,
    outgoing text NOT NULL,
    screen text,
    platform text NOT NULL,
    app text NOT NULL,
    system text,
    server text NOT NULL,
    at timestamptz NOT NULL DEFAULT now(),
    -- Когда отправить; пусто — отправлять не нужно, уже ушло или больше не пробуем
    send_at timestamptz,
    tries int NOT NULL DEFAULT 0,
    sent_at timestamptz,
    resolved_at timestamptz,
    resolved_by uuid REFERENCES users ON DELETE SET NULL
);
CREATE INDEX problems_send ON problems (send_at) WHERE send_at IS NOT NULL;
CREATE INDEX problems_open ON problems (at DESC) WHERE resolved_at IS NULL;
CREATE INDEX problems_user ON problems (user_id);

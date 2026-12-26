-- Уведомления на устройства: куда слать, что ещё не ушло и чем подписывать.

-- Устройство — это вход: вышли из аккаунта или вход закрыли — строка уходит вместе с ним
CREATE TABLE push_devices (
    session_id uuid PRIMARY KEY REFERENCES sessions ON DELETE CASCADE,
    kind text NOT NULL CHECK (kind IN ('web', 'apple')),
    -- Зашифрован: по адресу подписки её владельцу можно писать
    address text NOT NULL,
    -- Один браузер — одна подписка, кто бы в нём ни вошёл
    hash bytea NOT NULL UNIQUE,
    lang smallint NOT NULL DEFAULT 0,
    last_error text,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- Ждёт отправки. Ушедшее отсюда удаляется, поэтому после перезапуска повторов нет
CREATE TABLE push_queue (
    session_id uuid NOT NULL REFERENCES push_devices ON DELETE CASCADE,
    notification_id uuid NOT NULL REFERENCES notifications ON DELETE CASCADE,
    tries int NOT NULL DEFAULT 0,
    next_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (session_id, notification_id)
);
CREATE INDEX push_queue_next ON push_queue (next_at);
CREATE INDEX push_queue_notification ON push_queue (notification_id);

-- Ключи сервера, зашифрованные как и прочие секреты
CREATE TABLE push_keys (
    name text PRIMARY KEY CHECK (name IN ('vapid', 'apple')),
    secret text NOT NULL,
    key_id text,
    team_id text,
    last_error text
);

-- Каким уведомление ушло в очередь. Дополнили новой серией — `at` другое, и о нём скажут ещё раз
ALTER TABLE notifications ADD COLUMN pushed_at timestamptz;
UPDATE notifications SET pushed_at = at;
CREATE INDEX notifications_unpushed ON notifications (id) WHERE pushed_at IS DISTINCT FROM at;

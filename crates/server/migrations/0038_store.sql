-- Временные гости, жалобы и блокировка людей.

-- Гость живёт, пока не вышел `access_until`: потом его убирают вместе со всем, что он сделал
ALTER TABLE users ADD COLUMN guest boolean NOT NULL DEFAULT false;
CREATE INDEX users_guests ON users (access_until) WHERE guest;

CREATE TABLE reports (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    about_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    reason text NOT NULL CHECK (reason IN ('spam', 'abuse', 'sexual', 'other')),
    -- Сообщение, из-за которого жалуются: чат живёт в памяти, и сам текст к утру пропадёт
    text text,
    note text,
    -- Комната живёт в памяти, поэтому ссылки на неё быть не может
    room_id uuid,
    at timestamptz NOT NULL DEFAULT now(),
    resolved_at timestamptz,
    resolved_by uuid REFERENCES users ON DELETE SET NULL,
    CHECK (user_id <> about_id)
);
CREATE INDEX reports_open ON reports (at DESC) WHERE resolved_at IS NULL;
CREATE INDEX reports_about ON reports (about_id);
CREATE INDEX reports_user ON reports (user_id);

CREATE TABLE blocks (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    blocked_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, blocked_id),
    CHECK (user_id <> blocked_id)
);
CREATE INDEX blocks_blocked ON blocks (blocked_id);

ALTER TABLE notifications DROP CONSTRAINT notifications_kind_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_kind_check
    CHECK (kind IN ('episode', 'available', 'request', 'approved', 'declined', 'problem', 'friend', 'invite', 'advice', 'released', 'report'));

-- Свои аккаунты: имя для входа строчными буквами и медленный хеш пароля
CREATE TABLE logins (
    user_id uuid PRIMARY KEY REFERENCES users ON DELETE CASCADE,
    login text NOT NULL UNIQUE,
    password text NOT NULL,
    changed_at timestamptz NOT NULL DEFAULT now()
);
-- Одноразовые ссылки, по которым человек сам задаёт пароль. У человека одна: новая отменяет прежнюю
CREATE TABLE login_links (
    user_id uuid PRIMARY KEY REFERENCES users ON DELETE CASCADE,
    code_hash bytea NOT NULL UNIQUE,
    expires_at timestamptz NOT NULL
);

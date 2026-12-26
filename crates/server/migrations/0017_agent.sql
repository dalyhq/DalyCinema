-- Домашний агент: программа на домашнем компьютере, через которую сервер ходит на сайты выбранных источников и плагинов.
CREATE TABLE home_agent (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    -- Пока он один
    only_one boolean NOT NULL DEFAULT true UNIQUE CHECK (only_one),
    -- Сам токен показывается один раз и нигде не хранится
    token_hash bytea NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_seen_at timestamptz,
    -- Каким он был на связи в последний раз
    host text,
    version text,
    os text
);

-- Чья сеть, того и флаг: у источника из плагина действует флаг плагина
ALTER TABLE indexers ADD COLUMN via_agent boolean NOT NULL DEFAULT false;
ALTER TABLE plugins ADD COLUMN via_agent boolean NOT NULL DEFAULT false;

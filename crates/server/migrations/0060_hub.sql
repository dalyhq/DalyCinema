-- DalyHub: вход, общие друзья и мост с соседними сервисами. Хаб один, поэтому и строка одна
CREATE TABLE hub (
    id boolean PRIMARY KEY DEFAULT true CHECK (id),
    -- Меняется с каждым подключением: по ней работающий сервер замечает, что подключили командой
    rev uuid NOT NULL DEFAULT uuidv7(),
    -- Адрес для людей и адрес, по которому Хаб видит сам сервер: соседний контейнер, домашняя сеть
    url text NOT NULL,
    base text NOT NULL,
    name text NOT NULL,
    service_id uuid NOT NULL,
    issuer text NOT NULL,
    client_id text NOT NULL,
    -- Зашифрованы ключом сервера
    client_secret text NOT NULL,
    token text NOT NULL,
    friends_endpoint text NOT NULL,
    -- Каким адресом сервер назвался при подключении: сменится — Хабу скажем
    public_url text NOT NULL,
    paired_at timestamptz NOT NULL DEFAULT now()
);
-- Кого перевели с прежнего центра входа: вернуть нужно ровно их
CREATE TABLE hub_moves (
    user_id uuid PRIMARY KEY REFERENCES users ON DELETE CASCADE,
    issuer text NOT NULL,
    to_issuer text NOT NULL,
    at timestamptz NOT NULL DEFAULT now()
);
-- Что Хаб сказал о людях, которых здесь ещё не знают: пригодится, когда их переведут с прежнего центра
CREATE TABLE hub_people (
    sub uuid PRIMARY KEY,
    max_age int,
    private_session boolean NOT NULL,
    at timestamptz NOT NULL DEFAULT now()
);
ALTER TABLE users
    -- Возраст и закрытый доступ из Хаба живут отдельно от здешних: снимает их только он, а действует строгое из двух
    ADD COLUMN hub_max_age int,
    ADD COLUMN hub_closed boolean NOT NULL DEFAULT false;
-- Смотрел в приватной сессии: сам человек это видит, а друзья — нет
ALTER TABLE watch_state ADD COLUMN private boolean NOT NULL DEFAULT false;

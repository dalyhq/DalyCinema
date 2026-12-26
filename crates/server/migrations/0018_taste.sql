-- Рекомендации по всему кино, а не только по своим файлам, и смысл описаний числами.
CREATE EXTENSION IF NOT EXISTS vector;

-- Тайтлы, которых на сервере может и не быть: из них выбираются рекомендации
CREATE TABLE universe (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    source text NOT NULL,
    external_id bigint NOT NULL,
    kind text NOT NULL CHECK (kind IN ('movie', 'series')),
    anime boolean NOT NULL DEFAULT false,
    title text NOT NULL,
    original_title text,
    year int,
    overview text,
    runtime_ms bigint,
    rating real,
    votes int,
    popularity real,
    -- null — возраст неизвестен: людям с ограничением такое не показываем
    age_rating text,
    age int GENERATED ALWAYS AS (age_years(age_rating)) STORED,
    genres text[] NOT NULL DEFAULT '{}',
    keywords text[] NOT NULL DEFAULT '{}',
    studios text[] NOT NULL DEFAULT '{}',
    countries text[] NOT NULL DEFAULT '{}',
    franchise text,
    -- [{ name, job }]
    people jsonb NOT NULL DEFAULT '[]',
    poster text,
    backdrop text,
    -- Подробности (темы, люди, возраст) получены
    detailed_at timestamptz,
    -- Кому-то пригодился в последний раз: ненужное со временем убирается
    seen_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (source, kind, external_id)
);
CREATE INDEX universe_seen ON universe (seen_at);
-- О чём поставщика уже спрашивали: «tmdb:movie:12», «person:7», «theme:space»
CREATE TABLE universe_asked (
    key text PRIMARY KEY,
    at timestamptz NOT NULL DEFAULT now()
);

-- Вектор описания. Ровно одно из двух: свой тайтл или тайтл из universe
CREATE TABLE meanings (
    title_id uuid UNIQUE REFERENCES titles ON DELETE CASCADE,
    universe_id uuid UNIQUE REFERENCES universe ON DELETE CASCADE,
    -- Какой моделью и по какому тексту: другое — пересчитать
    model text NOT NULL,
    text_hash bytea NOT NULL,
    vector halfvec(384) NOT NULL,
    made_at timestamptz NOT NULL DEFAULT now(),
    CHECK (num_nonnulls(title_id, universe_id) = 1)
);

-- «Больше такого», «меньше такого», «не показывать» — и о том, чего на сервере нет
CREATE TABLE feedback (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    source text NOT NULL,
    kind text NOT NULL CHECK (kind IN ('movie', 'series')),
    external_id text NOT NULL,
    value text NOT NULL CHECK (value IN ('more', 'less', 'hide', 'liked', 'disliked')),
    -- Ответ из знакомства, а не с карточки
    onboarding boolean NOT NULL DEFAULT false,
    at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, source, kind, external_id)
);

-- Что показали и что из этого вышло: по этому видно, стали ли советы лучше
CREATE TABLE impressions (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    source text NOT NULL,
    kind text NOT NULL,
    external_id text NOT NULL,
    shelf text NOT NULL,
    place smallint NOT NULL,
    shown_at timestamptz NOT NULL DEFAULT now(),
    opened_at timestamptz,
    watched_at timestamptz,
    hidden_at timestamptz
);
CREATE INDEX impressions_user ON impressions (user_id, shown_at DESC);
CREATE INDEX impressions_shown ON impressions (shown_at);

-- Грани вкуса, которые человек выключил, и с какого времени считать вкус («начать заново»)
CREATE TABLE taste_state (
    user_id uuid PRIMARY KEY REFERENCES users ON DELETE CASCADE,
    muted text[] NOT NULL DEFAULT '{}',
    since timestamptz,
    onboarded_at timestamptz
);

-- Версии сети вкуса: включена не больше чем одна
CREATE TABLE taste_networks (
    version int GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    trained_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT false,
    rows int NOT NULL,
    -- Оценки на отложенной части: { network: {...}, rules: {...}, confidence }
    metrics jsonb NOT NULL,
    note text,
    weights bytea NOT NULL
);
CREATE UNIQUE INDEX taste_networks_active ON taste_networks (active) WHERE active;

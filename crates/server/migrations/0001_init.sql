CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- ─── Люди и вход ───
CREATE TABLE users (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    issuer text,
    subject text,
    email text,
    name text NOT NULL,
    avatar_url text,
    roles text[] NOT NULL DEFAULT '{}',
    -- Админ по claim провайдера: снимается им же. Роль, выданная вручную, живёт в roles
    idp_admin boolean NOT NULL DEFAULT false,
    settings jsonb NOT NULL DEFAULT '{}',
    created_at timestamptz NOT NULL DEFAULT now(),
    last_seen_at timestamptz,
    UNIQUE (issuer, subject)
);
CREATE INDEX users_email ON users (lower(email));

CREATE TABLE sessions (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    token_hash bytea NOT NULL UNIQUE,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    name text NOT NULL,
    platform text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_seen_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL
);
CREATE INDEX sessions_user ON sessions (user_id);

CREATE TABLE device_codes (
    device_hash bytea PRIMARY KEY,
    user_code text NOT NULL UNIQUE,
    name text NOT NULL,
    platform text NOT NULL,
    user_id uuid REFERENCES users ON DELETE CASCADE,
    expires_at timestamptz NOT NULL
);

CREATE TABLE server_settings (
    id boolean PRIMARY KEY DEFAULT true CHECK (id),
    data jsonb NOT NULL DEFAULT '{}'
);
INSERT INTO server_settings DEFAULT VALUES;

-- ─── Каталог: логические сущности ───
CREATE TABLE libraries (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    name text NOT NULL,
    kind text NOT NULL CHECK (kind IN ('movies', 'series', 'anime')),
    path text NOT NULL UNIQUE,
    enabled boolean NOT NULL DEFAULT true,
    last_scan_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE images (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    -- Откуда взята: адрес провайдера или путь файла. Одинаковый источник не качается дважды
    source text NOT NULL UNIQUE,
    ext text NOT NULL,
    width int,
    height int,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE franchises (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    key text UNIQUE,
    name text NOT NULL
);

CREATE TABLE titles (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    kind text NOT NULL CHECK (kind IN ('movie', 'series')),
    anime boolean NOT NULL DEFAULT false,
    title text NOT NULL,
    original_title text,
    native_title text,
    -- Нормализованные названия для сопоставления файлов
    search_names text[] NOT NULL DEFAULT '{}',
    year int,
    end_year int,
    overview text,
    tagline text,
    runtime_ms bigint,
    rating real,
    votes int,
    age_rating text,
    status text,
    original_lang text,
    countries text[] NOT NULL DEFAULT '{}',
    studios text[] NOT NULL DEFAULT '{}',
    genres text[] NOT NULL DEFAULT '{}',
    keywords text[] NOT NULL DEFAULT '{}',
    tmdb_id bigint,
    imdb_id text,
    anilist_id bigint,
    tvmaze_id bigint,
    poster_id uuid REFERENCES images ON DELETE SET NULL,
    backdrop_id uuid REFERENCES images ON DELETE SET NULL,
    franchise_id uuid REFERENCES franchises ON DELETE SET NULL,
    franchise_order int,
    -- Поля, исправленные вручную: обновление метаданных их не трогает
    locked text[] NOT NULL DEFAULT '{}',
    metadata_at timestamptz,
    added_at timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX titles_tmdb ON titles (kind, tmdb_id) WHERE tmdb_id IS NOT NULL;
CREATE UNIQUE INDEX titles_anilist ON titles (anilist_id) WHERE anilist_id IS NOT NULL;
CREATE UNIQUE INDEX titles_tvmaze ON titles (tvmaze_id) WHERE tvmaze_id IS NOT NULL;
CREATE INDEX titles_names ON titles USING gin (search_names);
CREATE INDEX titles_trgm ON titles USING gin ((title || ' ' || coalesce(original_title, '')) gin_trgm_ops);
CREATE INDEX titles_added ON titles (added_at DESC);

CREATE TABLE seasons (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    number int NOT NULL,
    name text,
    overview text,
    year int,
    poster_id uuid REFERENCES images ON DELETE SET NULL,
    UNIQUE (title_id, number)
);

CREATE TABLE episodes (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    season int NOT NULL,
    number int NOT NULL,
    absolute int,
    title text,
    overview text,
    still_id uuid REFERENCES images ON DELETE SET NULL,
    air_date date,
    runtime_ms bigint,
    UNIQUE (title_id, season, number)
);

CREATE TABLE people (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    name text NOT NULL,
    bio text,
    photo_id uuid REFERENCES images ON DELETE SET NULL,
    -- «tmdb:123», «anilist:45» или «name:…» для людей из .nfo
    key text NOT NULL UNIQUE
);
CREATE INDEX people_trgm ON people USING gin (name gin_trgm_ops);
CREATE TABLE credits (
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    person_id uuid NOT NULL REFERENCES people ON DELETE CASCADE,
    job text NOT NULL,
    role text NOT NULL DEFAULT '',
    ord int NOT NULL DEFAULT 0,
    PRIMARY KEY (title_id, person_id, job, role)
);
CREATE INDEX credits_person ON credits (person_id);

-- ─── Файлы: видео, звук и субтитры живут отдельно от серий ───
CREATE TABLE studios (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    name text NOT NULL UNIQUE,
    aliases text[] NOT NULL DEFAULT '{}'
);

CREATE TABLE files (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    library_id uuid NOT NULL REFERENCES libraries ON DELETE CASCADE,
    path text NOT NULL UNIQUE,
    kind text NOT NULL CHECK (kind IN ('video', 'audio', 'subtitle')),
    size_bytes bigint NOT NULL,
    mtime timestamptz NOT NULL,
    state text NOT NULL DEFAULT 'unmatched' CHECK (state IN ('matched', 'uncertain', 'unmatched', 'ignored')),
    -- Сопоставлен человеком: пересканирование не меняет
    manual boolean NOT NULL DEFAULT false,
    missing boolean NOT NULL DEFAULT false,
    title_id uuid REFERENCES titles ON DELETE SET NULL,
    guess jsonb NOT NULL DEFAULT '{}',
    label text,
    container text,
    duration_ms bigint,
    start_ms bigint NOT NULL DEFAULT 0,
    bitrate bigint,
    chapters jsonb NOT NULL DEFAULT '[]',
    probe_error text,
    keyframes int[],
    analyzed_at timestamptz,
    storyboard jsonb,
    added_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX files_title ON files (title_id);
CREATE INDEX files_library ON files (library_id);

-- Один файл может содержать две серии подряд, одна серия — лежать в нескольких файлах
CREATE TABLE file_episodes (
    file_id uuid NOT NULL REFERENCES files ON DELETE CASCADE,
    episode_id uuid NOT NULL REFERENCES episodes ON DELETE CASCADE,
    PRIMARY KEY (file_id, episode_id)
);
CREATE INDEX file_episodes_episode ON file_episodes (episode_id);

CREATE TABLE tracks (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    file_id uuid NOT NULL REFERENCES files ON DELETE CASCADE,
    idx int NOT NULL,
    kind text NOT NULL CHECK (kind IN ('video', 'audio', 'subtitle', 'attachment')),
    codec text NOT NULL,
    profile text,
    lang text,
    title text,
    studio_id uuid REFERENCES studios ON DELETE SET NULL,
    dub_type text NOT NULL DEFAULT 'unknown',
    channels int NOT NULL DEFAULT 0,
    sample_rate int,
    bitrate bigint,
    start_ms bigint NOT NULL DEFAULT 0,
    width int,
    height int,
    fps real,
    pix_fmt text,
    hdr text,
    level int,
    is_default boolean NOT NULL DEFAULT false,
    forced boolean NOT NULL DEFAULT false,
    sdh boolean NOT NULL DEFAULT false,
    commentary boolean NOT NULL DEFAULT false,
    UNIQUE (file_id, idx)
);
CREATE INDEX tracks_studio ON tracks (studio_id);

-- Сдвиг внешней озвучки свой для каждой версии видео
CREATE TABLE audio_offsets (
    video_file_id uuid NOT NULL REFERENCES files ON DELETE CASCADE,
    track_id uuid NOT NULL REFERENCES tracks ON DELETE CASCADE,
    offset_ms int NOT NULL,
    PRIMARY KEY (video_file_id, track_id)
);

CREATE TABLE markers (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    file_id uuid NOT NULL REFERENCES files ON DELETE CASCADE,
    type text NOT NULL CHECK (type IN ('recap', 'opening', 'ending', 'preview', 'credits')),
    start_ms bigint NOT NULL,
    end_ms bigint NOT NULL,
    confidence real NOT NULL,
    source text NOT NULL CHECK (source IN ('chapters', 'audio', 'black', 'manual')),
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK (end_ms > start_ms)
);
CREATE INDEX markers_file ON markers (file_id);

CREATE TABLE fingerprints (
    file_id uuid PRIMARY KEY REFERENCES files ON DELETE CASCADE,
    version int NOT NULL,
    head bytea NOT NULL,
    tail bytea NOT NULL,
    tail_offset_ms bigint NOT NULL
);

-- ─── Человек и просмотр ───
CREATE TABLE user_titles (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    in_list boolean NOT NULL DEFAULT false,
    listed_at timestamptz,
    liked smallint NOT NULL DEFAULT 0,
    liked_at timestamptz,
    prefs jsonb NOT NULL DEFAULT '{}',
    -- Убран из «Продолжить»; новый просмотр возвращает
    hidden boolean NOT NULL DEFAULT false,
    PRIMARY KEY (user_id, title_id)
);

CREATE TABLE watch_state (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    episode_id uuid REFERENCES episodes ON DELETE CASCADE,
    position_ms bigint NOT NULL DEFAULT 0,
    duration_ms bigint NOT NULL DEFAULT 0,
    watched boolean NOT NULL DEFAULT false,
    plays int NOT NULL DEFAULT 0,
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE NULLS NOT DISTINCT (user_id, title_id, episode_id)
);
CREATE INDEX watch_state_recent ON watch_state (user_id, updated_at DESC);

-- Журнал просмотров: одна строка на сеанс. Из него статистика и будущие «Итоги года»
CREATE TABLE watch_log (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    episode_id uuid REFERENCES episodes ON DELETE SET NULL,
    file_id uuid REFERENCES files ON DELETE SET NULL,
    audio_track_id uuid REFERENCES tracks ON DELETE SET NULL,
    platform text NOT NULL,
    watched_ms bigint NOT NULL DEFAULT 0,
    completed boolean NOT NULL DEFAULT false,
    started_at timestamptz NOT NULL DEFAULT now(),
    ended_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX watch_log_user ON watch_log (user_id, started_at DESC);

-- ─── Задачи, загрузки, источники ───
CREATE TABLE jobs (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    kind text NOT NULL,
    key text NOT NULL,
    payload jsonb NOT NULL DEFAULT '{}',
    label text NOT NULL,
    priority int NOT NULL DEFAULT 0,
    state text NOT NULL DEFAULT 'queued' CHECK (state IN ('queued', 'running', 'failed')),
    attempts int NOT NULL DEFAULT 0,
    -- Попросили ещё раз, пока задача шла: повторить сразу после неё
    again boolean NOT NULL DEFAULT false,
    progress real,
    error text,
    run_at timestamptz NOT NULL DEFAULT now(),
    started_at timestamptz,
    UNIQUE (kind, key)
);
CREATE INDEX jobs_next ON jobs (priority DESC, run_at) WHERE state = 'queued';

CREATE TABLE downloads (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    info_hash text NOT NULL UNIQUE,
    name text NOT NULL,
    source bytea,
    magnet text,
    library_id uuid NOT NULL REFERENCES libraries ON DELETE CASCADE,
    user_id uuid REFERENCES users ON DELETE SET NULL,
    title_id uuid REFERENCES titles ON DELETE SET NULL,
    files int[],
    state text NOT NULL DEFAULT 'queued',
    error text,
    size_bytes bigint NOT NULL DEFAULT 0,
    done_bytes bigint NOT NULL DEFAULT 0,
    added_at timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz
);

CREATE TABLE indexers (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    name text NOT NULL,
    url text NOT NULL,
    api_key text,
    enabled boolean NOT NULL DEFAULT true,
    last_error text,
    last_ok_at timestamptz
);

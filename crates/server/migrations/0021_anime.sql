-- Аниме: статус и оценка тайтла, номера сезонов у AniList, филлеры, перенос списков.

-- ─── Статус и оценка ───
-- Записано то, что человек поставил рукой или перенёс. Чего нет, то следует из просмотров и «Моего списка»: см. shelf_status.
-- «В планах» рукой — это «Мой список»; здесь planned бывает, только если тайтл уже начинали.
ALTER TABLE user_titles
    ADD COLUMN status text CHECK (status IN ('watching', 'planned', 'completed', 'paused', 'dropped')),
    ADD COLUMN status_at timestamptz,
    -- hand — человек, import — перенос. hand при пустом status значит «снял сам»: перенос его не вернёт
    ADD COLUMN status_by text CHECK (status_by IN ('hand', 'import')),
    ADD COLUMN score smallint CHECK (score BETWEEN 1 AND 10),
    ADD COLUMN score_at timestamptz,
    ADD COLUMN score_by text CHECK (score_by IN ('hand', 'import'));

-- Действующий статус. Своё слово держится, пока человек его не сменит; «В планах» и перенесённое уступают просмотру новее их.
-- done — видел всё, что есть; going — тайтл ещё выходит, и «всё» пока не всё.
CREATE FUNCTION shelf_status(status text, status_at timestamptz, status_by text, in_list boolean, started boolean, seen_at timestamptz, done boolean, going boolean)
RETURNS text LANGUAGE sql IMMUTABLE AS $$
    SELECT CASE
        WHEN status IS NOT NULL AND (status_by = 'hand' AND status <> 'planned' OR seen_at IS NULL OR seen_at <= status_at) THEN status
        WHEN done AND NOT going THEN 'completed'
        WHEN started THEN 'watching'
        WHEN in_list THEN 'planned'
    END
$$;
-- Выходит ли ещё: слова — как в follow::choice::ended
CREATE FUNCTION title_going(kind text, status text) RETURNS boolean LANGUAGE sql IMMUTABLE AS $$
    SELECT kind = 'series' AND coalesce(lower(status) NOT IN ('ended', 'canceled', 'cancelled', 'finished', 'released', 'completed'), false)
$$;

-- Что отметки говорят о вкусе: 1 — нравится, -1 — нет. Прямое слово важнее оценки, оценка — важнее «Брошено».
CREATE FUNCTION opinion(liked smallint, score smallint, status text) RETURNS smallint LANGUAGE sql IMMUTABLE AS $$
    SELECT (CASE WHEN liked <> 0 THEN liked WHEN score >= 8 THEN 1 WHEN score <= 4 THEN -1 WHEN status = 'dropped' THEN -1 ELSE 0 END)::smallint
$$;
CREATE FUNCTION opinion_at(liked smallint, liked_at timestamptz, score smallint, score_at timestamptz, status text, status_at timestamptz)
RETURNS timestamptz LANGUAGE sql IMMUTABLE AS $$
    SELECT CASE WHEN liked <> 0 THEN liked_at WHEN score >= 8 OR score <= 4 THEN score_at WHEN status = 'dropped' THEN status_at END
$$;

-- ─── AniList и Jikan ───
-- Ответы чужих служб: старый показывается сразу и обновляется в фоне
CREATE TABLE anime_cache (
    key text PRIMARY KEY,
    data jsonb NOT NULL,
    at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX anime_cache_at ON anime_cache (at);

-- Записи AniList, из которых состоит тайтл: там каждый сезон отдельно
CREATE TABLE anime_seasons (
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    ord int NOT NULL,
    anilist_id bigint NOT NULL,
    mal_id bigint,
    -- null — сколько серий, ещё неизвестно
    episodes int,
    -- Выходит сейчас: у самого тайтла статус первого сезона, а он давно окончен
    going boolean NOT NULL DEFAULT false,
    PRIMARY KEY (title_id, ord)
);
CREATE INDEX anime_seasons_anilist ON anime_seasons (anilist_id);

-- Серии не по первоисточнику и пересказы
ALTER TABLE episodes
    ADD COLUMN filler boolean NOT NULL DEFAULT false,
    ADD COLUMN recap boolean NOT NULL DEFAULT false;

-- ─── Перенос списка ───
-- У человека один перенос: новый заменяет прежний
CREATE TABLE anime_imports (
    user_id uuid PRIMARY KEY REFERENCES users ON DELETE CASCADE,
    -- Меняется с каждым новым переносом: задача прежнего видит, что она уже не нужна
    id uuid NOT NULL DEFAULT uuidv7(),
    source text NOT NULL CHECK (source IN ('anilist', 'mal')),
    -- Имя на AniList или имя файла
    name text NOT NULL,
    state text NOT NULL DEFAULT 'reading' CHECK (state IN ('reading', 'ready', 'running', 'done', 'failed')),
    done int NOT NULL DEFAULT 0,
    total int NOT NULL DEFAULT 0,
    items jsonb NOT NULL DEFAULT '[]',
    missing jsonb NOT NULL DEFAULT '[]',
    result jsonb,
    error text,
    at timestamptz NOT NULL DEFAULT now()
);

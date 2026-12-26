-- ─── Описание: сортировка, логотип, трейлеры, оценка критиков ───
ALTER TABLE titles
    ADD COLUMN sort_title text,
    ADD COLUMN logo_id uuid REFERENCES images ON DELETE SET NULL,
    -- [{ name, id, lang }] — ролики YouTube
    ADD COLUMN trailers jsonb NOT NULL DEFAULT '[]',
    -- По стобалльной шкале
    ADD COLUMN critic real;
ALTER TABLE episodes
    ADD COLUMN locked text[] NOT NULL DEFAULT '{}';
-- Имена закреплённого — как у полей в правке
UPDATE titles SET locked = array_replace(locked, 'keywords', 'tags'),
    nfo_locked = array_replace(array_replace(array_replace(nfo_locked, 'keywords', 'tags'), 'poster', 'images.poster'), 'backdrop', 'images.backdrop')
    WHERE locked && '{keywords}' OR nfo_locked && '{keywords,poster,backdrop}';
CREATE INDEX titles_poster ON titles (poster_id);
CREATE INDEX titles_backdrop ON titles (backdrop_id);
CREATE INDEX titles_logo ON titles (logo_id) WHERE logo_id IS NOT NULL;

-- По чему сортируем: без артикля, кавычек и прочего мусора впереди
CREATE FUNCTION sort_key(title text, sort_title text) RETURNS text LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT lower(regexp_replace(coalesce(sort_title, regexp_replace(title, '^(the|an|a)\s+', '', 'i')), '^[\s"''«»„“”‘’(\[….,—–-]+(?=.)', ''))
$$;
ALTER TABLE titles
    ADD COLUMN sort_key text GENERATED ALWAYS AS (sort_key(title, sort_title)) STORED,
    -- Буква для указателя сбоку; всё, что не буква, — «#»
    ADD COLUMN letter text GENERATED ALWAYS AS (
        CASE WHEN lower(left(sort_key(title, sort_title), 1)) <> upper(left(sort_key(title, sort_title), 1)) THEN upper(left(sort_key(title, sort_title), 1)) ELSE '#' END) STORED;

-- ─── Бонусы ───
-- Бонус — отдельный вид файла: всё, что ищет видео тайтла, его не видит
ALTER TABLE files DROP CONSTRAINT files_kind_check;
ALTER TABLE files ADD CONSTRAINT files_kind_check CHECK (kind IN ('video', 'audio', 'subtitle', 'extra'));
ALTER TABLE files
    ADD COLUMN extra text CHECK (extra IN ('trailer', 'behind', 'deleted', 'featurette', 'interview', 'short', 'other')),
    ADD CONSTRAINT files_extra CHECK ((kind = 'extra') = (extra IS NOT NULL)),
    ADD COLUMN still_id uuid REFERENCES images ON DELETE SET NULL,
    -- Кадр к каждой главе, по порядку глав
    ADD COLUMN chapter_images uuid[] NOT NULL DEFAULT '{}';

ALTER TABLE tracks ADD COLUMN color text;

-- Что лежит в папке: `starts_with(path, …)`
CREATE INDEX files_path_start ON files (path text_pattern_ops);
CREATE INDEX files_still ON files (still_id) WHERE still_id IS NOT NULL;
CREATE INDEX files_chapter_images ON files USING gin (chapter_images) WHERE chapter_images <> '{}';

-- ─── Сводка по файлам тайтла: фильтры каталога не перебирают дорожки ───
CREATE TABLE title_facts (
    title_id uuid PRIMARY KEY REFERENCES titles ON DELETE CASCADE,
    -- Есть что смотреть
    shown boolean NOT NULL,
    -- Где лежит то, что можно смотреть, и где лежит вообще всё: по второму решается доступ
    stored_in uuid[] NOT NULL,
    libraries uuid[] NOT NULL,
    height int,
    resolutions text[] NOT NULL,
    hdr boolean NOT NULL,
    audio_langs text[] NOT NULL,
    sub_langs text[] NOT NULL,
    dubs uuid[] NOT NULL,
    size_bytes bigint NOT NULL,
    duration_ms bigint,
    -- Сколько серий надо увидеть, чтобы сериал считался просмотренным
    must int NOT NULL,
    -- Кроме спецвыпусков, ничего нет
    specials boolean NOT NULL
);
-- Без ключа: дописывают сюда параллельно, и ждать друг друга никто не должен
CREATE TABLE title_facts_dirty (title_id uuid NOT NULL);

-- Считает заново то, что изменилось с прошлого раза. Зовёт читающий.
CREATE FUNCTION title_facts_refresh() RETURNS void LANGUAGE sql AS $$
    WITH gone AS (DELETE FROM title_facts_dirty RETURNING title_id), ids AS (SELECT DISTINCT title_id FROM gone)
    INSERT INTO title_facts
    SELECT t.id, v.shown, v.stored_in, v.libraries, k.height, k.resolutions, coalesce(k.hdr, false), k.audio_langs, k.sub_langs, k.dubs, v.size_bytes, v.duration_ms, e.must, e.specials
    FROM ids JOIN titles t ON t.id = ids.title_id
    CROSS JOIN LATERAL (
        SELECT count(*) FILTER (WHERE f.state = 'matched' AND NOT f.missing) > 0 AS shown,
               coalesce(array_agg(DISTINCT f.library_id) FILTER (WHERE f.state = 'matched' AND NOT f.missing), '{}') AS stored_in,
               coalesce(array_agg(DISTINCT f.library_id), '{}') AS libraries,
               coalesce(sum(f.size_bytes) FILTER (WHERE f.state = 'matched' AND NOT f.missing), 0)::bigint AS size_bytes,
               max(f.duration_ms) FILTER (WHERE f.state = 'matched' AND NOT f.missing) AS duration_ms
        FROM files f WHERE f.title_id = t.id AND f.kind = 'video') v
    CROSS JOIN LATERAL (
        SELECT max(h.height) AS height, bool_or(h.hdr IS NOT NULL) AS hdr,
               coalesce(array_agg(DISTINCT CASE WHEN h.height >= 1600 THEN '4k' WHEN h.height >= 900 THEN '1080' WHEN h.height >= 620 THEN '720' ELSE 'sd' END) FILTER (WHERE h.height IS NOT NULL), '{}') AS resolutions,
               coalesce(array_agg(DISTINCT h.lang) FILTER (WHERE h.kind = 'audio' AND h.lang IS NOT NULL AND NOT h.commentary), '{}') AS audio_langs,
               coalesce(array_agg(DISTINCT h.lang) FILTER (WHERE h.kind = 'subtitle' AND h.lang IS NOT NULL), '{}') AS sub_langs,
               coalesce(array_agg(DISTINCT h.studio_id) FILTER (WHERE h.kind = 'audio' AND h.studio_id IS NOT NULL), '{}') AS dubs
        FROM (SELECT tr.kind, tr.lang, tr.studio_id, tr.commentary, tr.hdr, CASE WHEN tr.kind = 'video' THEN greatest(tr.height, tr.width * 9 / 16) END AS height
              FROM files f JOIN tracks tr ON tr.file_id = f.id
              WHERE f.title_id = t.id AND f.kind <> 'extra' AND f.state = 'matched' AND NOT f.missing) h) k
    CROSS JOIN LATERAL (
        SELECT coalesce(nullif(count(DISTINCT ep.id) FILTER (WHERE ep.season > 0), 0), count(DISTINCT ep.id))::int AS must,
               count(*) FILTER (WHERE ep.season > 0) = 0 AS specials
        FROM episodes ep JOIN file_episodes fe ON fe.episode_id = ep.id JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND NOT f.missing
        WHERE ep.title_id = t.id) e
    ON CONFLICT (title_id) DO UPDATE SET shown = excluded.shown, stored_in = excluded.stored_in, libraries = excluded.libraries, height = excluded.height,
        resolutions = excluded.resolutions, hdr = excluded.hdr, audio_langs = excluded.audio_langs, sub_langs = excluded.sub_langs, dubs = excluded.dubs,
        size_bytes = excluded.size_bytes, duration_ms = excluded.duration_ms, must = excluded.must, specials = excluded.specials
$$;

CREATE FUNCTION files_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'INSERT' AND OLD.title_id IS NOT NULL THEN
        INSERT INTO title_facts_dirty VALUES (OLD.title_id);
    END IF;
    IF TG_OP <> 'DELETE' AND NEW.title_id IS NOT NULL AND (TG_OP = 'INSERT' OR NEW.title_id IS DISTINCT FROM OLD.title_id) THEN
        INSERT INTO title_facts_dirty VALUES (NEW.title_id);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER files_facts AFTER INSERT OR DELETE ON files FOR EACH ROW EXECUTE FUNCTION files_changed();
CREATE TRIGGER files_facts_update AFTER UPDATE ON files FOR EACH ROW
    WHEN ((OLD.title_id, OLD.library_id, OLD.kind, OLD.state, OLD.missing, OLD.size_bytes, OLD.duration_ms)
        IS DISTINCT FROM (NEW.title_id, NEW.library_id, NEW.kind, NEW.state, NEW.missing, NEW.size_bytes, NEW.duration_ms))
    EXECUTE FUNCTION files_changed();

CREATE FUNCTION tracks_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO title_facts_dirty SELECT title_id FROM files WHERE id = CASE WHEN TG_OP = 'DELETE' THEN OLD.file_id ELSE NEW.file_id END AND title_id IS NOT NULL;
    RETURN NULL;
END $$;
CREATE TRIGGER tracks_facts AFTER INSERT OR DELETE OR UPDATE OF kind, lang, studio_id, width, height, hdr, commentary ON tracks FOR EACH ROW EXECUTE FUNCTION tracks_changed();

CREATE FUNCTION episode_files_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO title_facts_dirty SELECT title_id FROM episodes WHERE id = CASE WHEN TG_OP = 'DELETE' THEN OLD.episode_id ELSE NEW.episode_id END;
    RETURN NULL;
END $$;
CREATE TRIGGER file_episodes_facts AFTER INSERT OR DELETE ON file_episodes FOR EACH ROW EXECUTE FUNCTION episode_files_changed();

INSERT INTO title_facts_dirty SELECT DISTINCT title_id FROM files WHERE title_id IS NOT NULL;
SELECT title_facts_refresh();

-- ─── Любимое: у тайтлов это оценка «нравится», у серий и людей — своя отметка ───
CREATE TABLE favorite_episodes (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    episode_id uuid NOT NULL REFERENCES episodes ON DELETE CASCADE,
    at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, episode_id)
);
CREATE INDEX favorite_episodes_episode ON favorite_episodes (episode_id);
CREATE TABLE favorite_people (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    person_id uuid NOT NULL REFERENCES people ON DELETE CASCADE,
    at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, person_id)
);
CREATE INDEX favorite_people_person ON favorite_people (person_id);

-- ─── Плейлисты ───
CREATE TABLE playlists (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    title text NOT NULL,
    description text,
    -- Виден всем; править могут владелец и те, кого он позвал
    shared boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX playlists_user ON playlists (user_id);
CREATE TABLE playlist_editors (
    playlist_id uuid NOT NULL REFERENCES playlists ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    PRIMARY KEY (playlist_id, user_id)
);
CREATE INDEX playlist_editors_user ON playlist_editors (user_id);
CREATE TABLE playlist_items (
    key uuid PRIMARY KEY DEFAULT uuidv7(),
    playlist_id uuid NOT NULL REFERENCES playlists ON DELETE CASCADE,
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    episode_id uuid REFERENCES episodes ON DELETE CASCADE,
    ord int NOT NULL
);
CREATE INDEX playlist_items_playlist ON playlist_items (playlist_id, ord);
CREATE INDEX playlist_items_title ON playlist_items (title_id);
CREATE INDEX playlist_items_episode ON playlist_items (episode_id) WHERE episode_id IS NOT NULL;

-- ─── Медиатеки: несколько папок и свои настройки ───
-- path остаётся главной папкой: туда складываются загрузки
ALTER TABLE libraries
    ADD COLUMN extra_paths text[] NOT NULL DEFAULT '{}',
    -- Какую именно папку обходили в прошлый раз: на месте отключённого диска остаётся другая, пустая
    ADD COLUMN roots jsonb NOT NULL DEFAULT '{}',
    ADD COLUMN options jsonb NOT NULL DEFAULT '{}';

-- Когда субтитры искали сами: чаще раза в неделю одно и то же не спрашиваем
CREATE TABLE subtitle_tries (
    file_id uuid NOT NULL REFERENCES files ON DELETE CASCADE,
    lang text NOT NULL,
    at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (file_id, lang)
);

-- Удаляя серию, база ищет её отметки у всех
CREATE INDEX watch_state_title ON watch_state (title_id);
CREATE INDEX watch_state_episode ON watch_state (episode_id) WHERE episode_id IS NOT NULL;

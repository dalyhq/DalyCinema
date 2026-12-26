-- Чья озвучка есть у серии: в файлах и в раздачах, которые серверу уже попадались
CREATE TABLE dubs (
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    -- null — фильм
    episode_id uuid REFERENCES episodes ON DELETE CASCADE,
    studio_id uuid NOT NULL REFERENCES studios ON DELETE CASCADE,
    -- Лежит на сервере; иначе её видели только в раздаче
    here boolean NOT NULL,
    -- Новостью больше не станет: о ней сказали или она не новая
    told boolean NOT NULL DEFAULT true,
    at timestamptz NOT NULL DEFAULT now(),
    UNIQUE NULLS NOT DISTINCT (title_id, episode_id, studio_id, here)
);
CREATE INDEX dubs_news ON dubs (title_id) WHERE NOT told;
CREATE INDEX dubs_studio ON dubs (studio_id);

-- Кому о серии в его озвучке уже сказали: второй раз не скажут, даже если уведомление удалено
CREATE TABLE dub_told (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    episode_id uuid NOT NULL REFERENCES episodes ON DELETE CASCADE,
    PRIMARY KEY (user_id, episode_id)
);

INSERT INTO dubs (title_id, episode_id, studio_id, here)
SELECT DISTINCT e.title_id, e.id, tr.studio_id, true
FROM titles t JOIN episodes e ON e.title_id = t.id JOIN file_episodes fe ON fe.episode_id = e.id
    JOIN files f ON f.id = fe.file_id AND f.kind <> 'extra' AND f.state = 'matched' AND NOT f.missing
    JOIN tracks tr ON tr.file_id = f.id AND tr.kind = 'audio' AND tr.studio_id IS NOT NULL
WHERE t.anime;

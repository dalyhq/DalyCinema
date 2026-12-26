-- Фильмы: когда вышли в кино и когда — в хорошем качестве, и кому об этом сказать.

CREATE TABLE premieres (
    tmdb_id bigint PRIMARY KEY,
    cinema date NOT NULL,
    -- Первый цифровой или дисковый выпуск в любой стране; null — ещё не объявлен
    home date,
    -- Раньше объявленного: поиск раздач нашёл запись не с экрана
    found_at timestamptz,
    age_rating text,
    -- Карточка для полок; null — фильм узнали не из списков, а по его странице
    hit jsonb,
    popularity double precision NOT NULL DEFAULT 0,
    listed_at timestamptz,
    checked_at timestamptz
);

-- «Сообщить, когда выйдет»: только весть, ничего не ищется и не качается
CREATE TABLE release_waits (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, title_id)
);
CREATE INDEX release_waits_title ON release_waits (title_id);

ALTER TABLE notifications DROP CONSTRAINT notifications_kind_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_kind_check
    CHECK (kind IN ('episode', 'available', 'request', 'approved', 'declined', 'problem', 'friend', 'invite', 'advice', 'released'));

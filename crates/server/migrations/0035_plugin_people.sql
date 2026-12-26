-- Плагины и люди: у каждого свой вход на сайт плагина и свои настройки, своя память и согласие рассказать о просмотре.
ALTER TABLE plugins
    -- Вход, общий для всех, и приложение OAuth. Зашифрованы ключом сервера
    ADD COLUMN account text,
    ADD COLUMN oauth_app text,
    -- Кто не подключил свой аккаунт, пользуется общим
    ADD COLUMN shared_account boolean NOT NULL DEFAULT true;

-- Удалили человека или плагин — уходит всё. Секреты, вход и cookie зашифрованы
CREATE TABLE plugin_people (
    plugin_id uuid NOT NULL REFERENCES plugins ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    settings jsonb NOT NULL DEFAULT '{}',
    secrets text,
    account text,
    cookies text,
    -- Ходить через агента на компьютере самого человека
    own_agent boolean NOT NULL DEFAULT false,
    needs_login boolean NOT NULL DEFAULT false,
    last_error text,
    last_ok_at timestamptz,
    -- Разрешил ли человек рассказывать плагину, что он смотрит
    watching boolean NOT NULL DEFAULT false,
    PRIMARY KEY (plugin_id, user_id)
);
CREATE INDEX plugin_people_user ON plugin_people (user_id);

CREATE TABLE plugin_people_store (
    plugin_id uuid NOT NULL REFERENCES plugins ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    -- Узнанное под своим аккаунтом: уходит вместе с ним. Остальное — память о человеке
    account boolean NOT NULL,
    key text NOT NULL,
    value text NOT NULL,
    PRIMARY KEY (plugin_id, user_id, account, key)
);
CREATE INDEX plugin_people_store_user ON plugin_people_store (user_id);

-- Что ждёт отправки плагинам. Дошедшее хранится сутки: по нему видно, что второй раз о том же говорить не надо
CREATE TABLE plugin_watching (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    -- Его видит плагин: у повторов он тот же
    event_id uuid NOT NULL DEFAULT uuidv7(),
    plugin_id uuid NOT NULL,
    user_id uuid NOT NULL,
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    episode_id uuid REFERENCES episodes ON DELETE CASCADE,
    kind text NOT NULL CHECK (kind IN ('started', 'finished', 'rated', 'unrated', 'listed', 'unlisted')),
    score int,
    at timestamptz NOT NULL DEFAULT now(),
    tries int NOT NULL DEFAULT 0,
    next_at timestamptz NOT NULL,
    done_at timestamptz,
    FOREIGN KEY (plugin_id, user_id) REFERENCES plugin_people ON DELETE CASCADE
);
CREATE INDEX plugin_watching_next ON plugin_watching (plugin_id, user_id, id) WHERE done_at IS NULL;
CREATE INDEX plugin_watching_same ON plugin_watching (user_id, title_id, kind);
CREATE INDEX plugin_watching_title ON plugin_watching (title_id);
CREATE INDEX plugin_watching_episode ON plugin_watching (episode_id);

-- Просмотр меняют из десятка мест, поэтому очередь наполняет сама база. Несогласным это стоит одного поиска по индексу
CREATE FUNCTION plugin_heard(who uuid, what text, title uuid, episode uuid, value int) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM plugin_people WHERE user_id = who AND watching) THEN
        RETURN;
    END IF;
    -- Передумал сразу: уйдёт только последнее
    IF what IN ('rated', 'unrated', 'listed', 'unlisted') THEN
        DELETE FROM plugin_watching w WHERE w.user_id = who AND w.title_id = title AND w.done_at IS NULL AND w.tries = 0
            AND w.kind = ANY (CASE WHEN what IN ('rated', 'unrated') THEN ARRAY['rated', 'unrated'] ELSE ARRAY['listed', 'unlisted'] END);
    END IF;
    INSERT INTO plugin_watching (plugin_id, user_id, title_id, episode_id, kind, score, next_at)
    SELECT pp.plugin_id, who, title, episode, what, value,
           now() + CASE WHEN what IN ('started', 'finished') THEN interval '0' ELSE interval '5 seconds' END
    FROM plugin_people pp JOIN plugins p ON p.id = pp.plugin_id
    WHERE pp.user_id = who AND pp.watching AND p.enabled AND p.about->'provides' ? 'watching'
      -- Вернулся к той же серии через час — это тот же просмотр
      AND NOT (what IN ('started', 'finished') AND EXISTS (
          SELECT 1 FROM plugin_watching w WHERE w.plugin_id = pp.plugin_id AND w.user_id = who AND w.title_id = title
             AND w.episode_id IS NOT DISTINCT FROM episode AND w.kind = what AND w.at > now() - interval '3 hours'));
END $$;

CREATE FUNCTION plugin_heard_watch() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.watched AND (TG_OP = 'INSERT' OR NOT OLD.watched OR NEW.plays > OLD.plays) THEN
        PERFORM plugin_heard(NEW.user_id, 'finished', NEW.title_id, NEW.episode_id, NULL);
    ELSIF TG_OP = 'INSERT' OR OLD.watched AND OLD.position_ms = 0 AND NEW.position_ms > 0 THEN
        PERFORM plugin_heard(NEW.user_id, 'started', NEW.title_id, NEW.episode_id, NULL);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER plugin_heard AFTER INSERT OR UPDATE OF watched, plays, position_ms ON watch_state
    FOR EACH ROW EXECUTE FUNCTION plugin_heard_watch();

-- Перенесённое из других служб — не поступок человека
CREATE FUNCTION plugin_heard_mark() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    old_score int := CASE WHEN TG_OP = 'UPDATE' THEN OLD.score END;
    old_listed boolean := TG_OP = 'UPDATE' AND OLD.in_list;
BEGIN
    IF NEW.score IS DISTINCT FROM old_score AND NEW.score_by IS DISTINCT FROM 'import' THEN
        PERFORM plugin_heard(NEW.user_id, CASE WHEN NEW.score IS NULL THEN 'unrated' ELSE 'rated' END, NEW.title_id, NULL, NEW.score);
    END IF;
    IF NEW.in_list <> old_listed AND NEW.status_by IS DISTINCT FROM 'import' THEN
        PERFORM plugin_heard(NEW.user_id, CASE WHEN NEW.in_list THEN 'listed' ELSE 'unlisted' END, NEW.title_id, NULL, NULL);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER plugin_heard AFTER INSERT OR UPDATE OF score, in_list ON user_titles
    FOR EACH ROW EXECUTE FUNCTION plugin_heard_mark();

-- Какая возможность плагина работает, а какая нет
CREATE TABLE plugin_abilities (
    plugin_id uuid NOT NULL REFERENCES plugins ON DELETE CASCADE,
    ability text NOT NULL,
    calls bigint NOT NULL DEFAULT 0,
    failures bigint NOT NULL DEFAULT 0,
    last_at timestamptz NOT NULL DEFAULT now(),
    last_ms int NOT NULL,
    error text,
    PRIMARY KEY (plugin_id, ability)
);

-- Подобрал сам сервер, пока человек смотрел
ALTER TABLE tracks ADD COLUMN found boolean NOT NULL DEFAULT false;

-- Подборки, которые человек складывает сам. Франшизы собираются отдельно — по описаниям.
CREATE TABLE collections (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    title text NOT NULL,
    -- false — видна только владельцу
    shared boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX collections_user ON collections (user_id);
CREATE TABLE collection_titles (
    collection_id uuid NOT NULL REFERENCES collections ON DELETE CASCADE,
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    ord int NOT NULL,
    PRIMARY KEY (collection_id, title_id)
);
CREATE INDEX collection_titles_title ON collection_titles (title_id);

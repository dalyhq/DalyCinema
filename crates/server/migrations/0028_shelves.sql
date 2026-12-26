-- Свои полки человека: сохранённый отбор каталога. Хранится сам запрос, а не найденное, поэтому полка живая.
CREATE TABLE shelves (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    title text NOT NULL,
    section text NOT NULL CHECK (section IN ('movies', 'series', 'anime')),
    -- all — всё кино, server — только то, что лежит здесь
    source text NOT NULL CHECK (source IN ('all', 'server')),
    query text NOT NULL,
    home boolean NOT NULL DEFAULT false,
    ord int NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX shelves_user ON shelves (user_id, ord);

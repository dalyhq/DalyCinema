-- Источник вдруг перестал находить то, что находил раньше: сайт изменился.
ALTER TABLE indexers
    -- Запросы, по которым он точно что-то находил: ими его и проверяют
    ADD COLUMN proofs jsonb NOT NULL DEFAULT '[]',
    -- Пустых ответов подряд
    ADD COLUMN blanks int NOT NULL DEFAULT 0,
    ADD COLUMN proved_at timestamptz,
    ADD COLUMN changed_at timestamptz;

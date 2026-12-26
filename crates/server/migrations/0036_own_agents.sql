-- Домашние агенты людей: у каждого свои компьютеры и свои токены. Общий агент остаётся один — это строка без человека.
ALTER TABLE home_agent
    DROP COLUMN only_one,
    ADD COLUMN user_id uuid REFERENCES users ON DELETE CASCADE,
    -- Как человек назвал этот компьютер
    ADD COLUMN name text,
    -- Через него идут запросы человека, пока он на связи
    ADD COLUMN is_main boolean NOT NULL DEFAULT false;
CREATE UNIQUE INDEX home_agent_shared ON home_agent ((true)) WHERE user_id IS NULL;
CREATE UNIQUE INDEX home_agent_main ON home_agent (user_id) WHERE is_main;
CREATE UNIQUE INDEX home_agent_token ON home_agent (token_hash);
CREATE INDEX home_agent_user ON home_agent (user_id);

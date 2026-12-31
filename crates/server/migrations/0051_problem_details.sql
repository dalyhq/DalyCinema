-- Что помогает найти причину: последние шаги (виды экранов и ответы сервера, без названий) и снимок, если человек его приложил
ALTER TABLE problems ADD COLUMN trail jsonb NOT NULL DEFAULT '[]', ADD COLUMN shot bytea;

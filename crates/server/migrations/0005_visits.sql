-- Картинка без расширения ещё не скачана: файл появится, когда её впервые попросят
ALTER TABLE images ALTER COLUMN ext DROP NOT NULL;

-- Когда открывали тайтл, к которому никогда не было видео. NULL — видео есть или было, убирать нельзя
ALTER TABLE titles ADD COLUMN opened_at timestamptz;

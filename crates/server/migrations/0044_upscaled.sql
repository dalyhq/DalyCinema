-- Готовый 4K: версия, которую сервер сделал заранее из другой версии того же видео.
ALTER TABLE files
    -- Исходную удалили — версия остаётся сама по себе
    ADD COLUMN made_from uuid REFERENCES files ON DELETE SET NULL,
    -- { net, from — ступень исходной, ms — сколько считали, frames, mpx — миллионов точек исходной, bytes }: последние — для оценки следующих
    ADD COLUMN upscaled jsonb;
CREATE INDEX files_made_from ON files (made_from) WHERE made_from IS NOT NULL;

-- Отметки у двух версий общие и лежат у исходной. Уходит она — они достаются улучшенной
CREATE FUNCTION upscaled_inherits() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO markers (file_id, type, start_ms, end_ms, confidence, source)
        SELECT f.id, m.type, m.start_ms, m.end_ms, m.confidence, m.source FROM files f JOIN markers m ON m.file_id = OLD.id WHERE f.made_from = OLD.id;
    RETURN OLD;
END $$;
CREATE TRIGGER upscaled_inherits BEFORE DELETE ON files FOR EACH ROW EXECUTE FUNCTION upscaled_inherits();

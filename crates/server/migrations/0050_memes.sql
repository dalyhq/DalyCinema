-- Мем — это всегда картинка: своя, встроенный рисунок со своим звуком или кадр из видео. Звуки сами по себе не прижились и в выпуск не попали
DELETE FROM stickers WHERE image IS NULL;
ALTER TABLE stickers
    -- Имя встроенного рисунка: сам он лежит у сайта
    ADD COLUMN drawing text,
    -- Видео со звуком; image тогда — его кадр
    ADD COLUMN clip bytea,
    ADD COLUMN clip_id uuid,
    DROP CONSTRAINT stickers_check,
    ADD CONSTRAINT stickers_picture CHECK (image IS NOT NULL OR drawing IS NOT NULL);

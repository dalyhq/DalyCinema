-- Звук отличают по значку: смайлик на цветном фоне. Звук без картинки живёт в той же таблице: бросают и видят его так же, как мем
ALTER TABLE stickers
    ADD COLUMN sound_icon text,
    ADD COLUMN sound_color text,
    ALTER COLUMN mime DROP NOT NULL,
    ALTER COLUMN image DROP NOT NULL,
    ADD CHECK (image IS NOT NULL OR sound IS NOT NULL);

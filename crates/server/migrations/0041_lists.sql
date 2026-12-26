-- Перенос списков: кроме аниме — файлы самой DalyCinema, Letterboxd и IMDb. Строка у человека по-прежнему одна.
-- Начатое прежним сервером не дочитать: строки списка теперь другие
DELETE FROM anime_imports WHERE state <> 'done';
ALTER TABLE anime_imports
    DROP CONSTRAINT anime_imports_source_check,
    ADD CONSTRAINT anime_imports_source_check CHECK (source IN ('anilist', 'mal', 'dalycinema', 'letterboxd', 'imdb')),
    -- Сколько из найденного уже стоит здесь так же или по-своему: перенос этого не тронет
    ADD COLUMN known int NOT NULL DEFAULT 0;

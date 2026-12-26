-- Раздачу можно смотреть, не скачивая: её файлы сразу лежат в каталоге, а на диск попадает то, что смотрят.
-- keep = false — только просмотр: место ограничено и освобождается само.
ALTER TABLE downloads ADD COLUMN keep boolean NOT NULL DEFAULT true;

-- Файл внутри раздачи, путь вида torrent://<хеш>/<путь в раздаче>. После переноса в медиатеку связь исчезает.
ALTER TABLE files ADD COLUMN torrent_id uuid REFERENCES downloads ON DELETE CASCADE;
ALTER TABLE files ADD COLUMN torrent_index int;
-- Дорожки прочитаны из самого файла, а не переняты у соседней серии
ALTER TABLE files ADD COLUMN probed boolean NOT NULL DEFAULT true;
CREATE UNIQUE INDEX files_torrent ON files (torrent_id, torrent_index) WHERE torrent_id IS NOT NULL;

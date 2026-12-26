-- Замки `.nfo` отдельно от правок человека: файл рядом с видео не должен затирать сделанное в интерфейсе.
ALTER TABLE titles ADD COLUMN nfo_locked text[] NOT NULL DEFAULT '{}';
UPDATE titles SET nfo_locked = locked, locked = '{}';

-- Человек посмотрел отметки. Он мог и удалить все: тогда ручных строк нет, но искать заново нельзя.
ALTER TABLE files ADD COLUMN markers_checked boolean NOT NULL DEFAULT false;
UPDATE files SET markers_checked = true WHERE id IN (SELECT file_id FROM markers WHERE source = 'manual');

-- Раздача скачана целиком. После сбоя остаётся перенести файлы, а не качать их снова.
ALTER TABLE downloads ADD COLUMN downloaded boolean NOT NULL DEFAULT false;

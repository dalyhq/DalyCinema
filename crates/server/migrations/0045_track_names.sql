-- Подписи дорожек MP4 раньше не читались: «Русский» восемь раз подряд. Такие файлы раздач перечитаются при следующем просмотре.
UPDATE files f SET probed = false
WHERE f.torrent_id IS NOT NULL AND f.kind = 'video' AND f.probed AND f.container LIKE '%mp4%'
  AND EXISTS (SELECT 1 FROM tracks t WHERE t.file_id = f.id AND t.kind = 'audio' AND t.title IS NULL);

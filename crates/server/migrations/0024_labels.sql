-- Кадр 1600×900 подписывали «1080p»: ближе всего, но неправда
UPDATE files f SET label = '900p' || substr(f.label, 6)
FROM tracks t
WHERE t.file_id = f.id AND t.kind = 'video' AND f.label LIKE '1080p%'
    AND greatest(t.height, t.width * 9 / 16) BETWEEN 861 AND 940;

-- Прав стало больше, и выдают их порознь: `finder` сам выбирает раздачу из источников и сразу смотрит,
-- `downloader` ещё и оставляет её на сервере, `approver` решает чужие заявки.

-- Прежде заявки решал тот, кто качает: у кого это право было, у того и останется
UPDATE users SET roles = array(SELECT DISTINCT r FROM unnest(roles || '{approver}') r ORDER BY r) WHERE 'downloader' = ANY (roles);
UPDATE invites SET roles = array(SELECT DISTINCT r FROM unnest(roles || '{approver}') r ORDER BY r) WHERE 'downloader' = ANY (roles);
UPDATE presets SET roles = array(SELECT DISTINCT r FROM unnest(roles || '{approver}') r ORDER BY r) WHERE 'downloader' = ANY (roles);

-- Готовые наборы названы по тому, что человеку можно. Правленное администратором остаётся как есть
UPDATE presets SET name = 'Друг', roles = '{finder,viewer}', limits = '{}'
WHERE builtin AND name = 'Семья' AND roles = '{viewer}' AND library_ids IS NULL AND max_age IS NULL AND limits = '{"autoApprove": true}'
    AND NOT EXISTS (SELECT 1 FROM presets WHERE lower(name) = 'друг');
UPDATE presets SET name = 'Зритель', created_at = created_at + interval '2 microseconds'
WHERE builtin AND name = 'Гость' AND NOT EXISTS (SELECT 1 FROM presets WHERE lower(name) = 'зритель');
UPDATE presets SET name = 'Детский', created_at = created_at + interval '3 microseconds'
WHERE builtin AND name = 'Ребёнок' AND NOT EXISTS (SELECT 1 FROM presets WHERE lower(name) = 'детский');

INSERT INTO presets (name, roles, builtin, created_at)
SELECT name, roles, true, coalesce((SELECT min(created_at) FROM presets WHERE builtin), now()) + step
FROM (VALUES
    ('Друг', '{finder,viewer}'::text[], interval '0'),
    ('Помощник', '{approver,downloader,viewer}'::text[], interval '1 microsecond')
) AS new (name, roles, step)
WHERE NOT EXISTS (SELECT 1 FROM presets p WHERE lower(p.name) = lower(new.name));

-- С кем смотрел вместе: чужие id из той же комнаты. Нужны итогам года.
ALTER TABLE watch_log ADD COLUMN beside uuid[] NOT NULL DEFAULT '{}';

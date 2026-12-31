-- Случайный номер установки: разработчики отличают серверы в сообщениях о проблемах, не зная, чьи они
ALTER TABLE server_settings ADD COLUMN installation uuid NOT NULL DEFAULT gen_random_uuid();

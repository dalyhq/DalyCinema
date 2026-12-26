-- Личные плагины: поставленный человеком из каталога работает только у него. Без хозяина — общий, для всех.
ALTER TABLE plugins
    ADD COLUMN owner_id uuid REFERENCES users ON DELETE CASCADE,
    DROP CONSTRAINT plugins_key_key;
CREATE UNIQUE INDEX plugins_common_key ON plugins (key) WHERE owner_id IS NULL;
CREATE UNIQUE INDEX plugins_owner_key ON plugins (owner_id, key) WHERE owner_id IS NOT NULL;

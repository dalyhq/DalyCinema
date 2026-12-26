-- Язык устройства — кодом, а не номером в тройке: языков в locales/ может прибавиться.
ALTER TABLE push_devices ALTER lang DROP DEFAULT;
ALTER TABLE push_devices ALTER lang TYPE text USING CASE WHEN lang <= 0 THEN 'ru' WHEN lang = 1 THEN 'en' ELSE 'uk' END;

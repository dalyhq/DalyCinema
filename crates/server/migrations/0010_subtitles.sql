-- Субтитры, которые загрузил человек: дорожка видеофайла, но не из него самого. Обход папок её не трогает,
-- а текст лежит в папке самой дорожки.
ALTER TABLE tracks ADD COLUMN uploaded boolean NOT NULL DEFAULT false;

-- Сдвиг субтитров у каждого свой: он зависит от того, что человек смотрит и на чём
CREATE TABLE subtitle_offsets (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    video_file_id uuid NOT NULL REFERENCES files ON DELETE CASCADE,
    track_id uuid NOT NULL REFERENCES tracks ON DELETE CASCADE,
    offset_ms int NOT NULL,
    PRIMARY KEY (user_id, video_file_id, track_id)
);

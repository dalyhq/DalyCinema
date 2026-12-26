-- Журнал передачи: как видео доходило до зрителя. По нему видно, кто виноват в рывках: сеть, сервер, раздача или само устройство
CREATE TABLE flows (
    -- Номер сеанса просмотра
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    title_id uuid NOT NULL REFERENCES titles ON DELETE CASCADE,
    episode text,
    platform text NOT NULL,
    device text,
    -- Что и как отдаётся: способ, причина, высота, битрейт, частота кадров, раздача ли
    way jsonb NOT NULL,
    -- Что рассказало о себе устройство
    about jsonb,
    -- Сколько отрезков прошло гладко, а сколько — с бедой каждого вида
    smooth integer NOT NULL DEFAULT 0,
    trouble jsonb NOT NULL DEFAULT '{}',
    started_at timestamptz NOT NULL,
    last_at timestamptz NOT NULL
);
CREATE INDEX flows_last ON flows (last_at DESC);
CREATE INDEX flows_user ON flows (user_id, last_at DESC);
CREATE TABLE flow_lines (
    flow_id uuid NOT NULL REFERENCES flows ON DELETE CASCADE,
    n integer NOT NULL,
    at timestamptz NOT NULL,
    position_ms bigint NOT NULL,
    data jsonb NOT NULL,
    PRIMARY KEY (flow_id, n)
);

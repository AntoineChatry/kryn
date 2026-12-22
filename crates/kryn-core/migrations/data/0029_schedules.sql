-- data.db v29: messages sent to an agent at a chosen time. Local date and time, so that 9:00
-- stays 9:00 when the clocks change; `next_at` is the next one in UTC.
CREATE TABLE schedules (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id  INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    prompt      TEXT NOT NULL,
    -- In config.db. NULL: the general assistant.
    agent_id    INTEGER,
    provider_id INTEGER NOT NULL,
    model       TEXT NOT NULL,
    -- Bit 0 Sunday … bit 6 Saturday; 0: once, on `on_date`.
    days        INTEGER NOT NULL CHECK (days BETWEEN 0 AND 127),
    at_time     TEXT NOT NULL,
    on_date     TEXT,
    paused      INTEGER NOT NULL DEFAULT 0,
    -- NULL: none to come.
    next_at     TEXT,
    -- The last one not done in time, until the user launches it or leaves it.
    missed_at   TEXT,
    last_error  TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
ALTER TABLE sessions ADD COLUMN schedule_id INTEGER REFERENCES schedules (id) ON DELETE SET NULL;
CREATE INDEX sessions_schedule ON sessions (schedule_id);

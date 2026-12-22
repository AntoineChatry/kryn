-- data.db v28: what the side questions used, for the statistics and the costs. Never the
-- question nor the answer.
CREATE TABLE side_answers (
    id            INTEGER PRIMARY KEY,
    session_id    INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    provider_name TEXT NOT NULL,
    model         TEXT NOT NULL,
    status        TEXT NOT NULL CHECK (status IN ('done', 'cancelled', 'error')),
    metrics       TEXT,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE INDEX side_answers_session ON side_answers (session_id);

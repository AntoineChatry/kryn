-- data.db v34: summaries of the beginning of a conversation, sent to the model in place of the
-- messages up to `up_to`, which stay stored and shown. Each only goes to the server that wrote
-- it: it may quote a secret file allowed for this one.
CREATE TABLE summaries (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id    INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    -- Last message summarized.
    up_to         INTEGER NOT NULL,
    -- Last message the model had read to write it: the summary may tell of it too.
    read_to       INTEGER NOT NULL,
    text          TEXT NOT NULL,
    destination   TEXT NOT NULL,
    provider_name TEXT NOT NULL,
    model         TEXT NOT NULL,
    -- What the server counted for the whole conversation, to write it.
    prompt_tokens INTEGER,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
CREATE INDEX summaries_session ON summaries (session_id);

-- What it cost to write them is counted as that of the side questions.
ALTER TABLE side_answers ADD COLUMN kind TEXT NOT NULL DEFAULT 'question' CHECK (kind IN ('question', 'summary'));

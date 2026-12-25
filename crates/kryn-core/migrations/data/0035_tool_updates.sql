-- data.db v35: when the user gave a session the tools chosen for the assistant since (see
-- `sessions::update_assistant_tools`). Told to the model with the next message of the user: it
-- otherwise goes by what it answered before about its tools.
CREATE TABLE tool_updates (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    -- Last message of the session then.
    after      INTEGER NOT NULL,
    -- JSON arrays of names.
    added      TEXT NOT NULL CHECK (json_valid(added)),
    removed    TEXT NOT NULL CHECK (json_valid(removed)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
CREATE INDEX tool_updates_session ON tool_updates (session_id);

-- data.db v3: chat sessions and messages (docs/DESIGN.md §4.4, §4.6, step 1.5).
--
-- A session belongs to a project. Removing a project from LocalPilot removes its
-- sessions (the project's files are never touched).
-- Providers live in config.db: no foreign key across files, the provider name is
-- copied so the history stays readable if the provider is deleted.

CREATE TABLE sessions (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id    INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    title         TEXT NOT NULL,
    provider_id   INTEGER NOT NULL,
    provider_name TEXT NOT NULL,
    model         TEXT NOT NULL,
    -- idle | running | error | cancelled | interrupted
    status        TEXT NOT NULL DEFAULT 'idle'
                  CHECK (status IN ('idle', 'running', 'error', 'cancelled', 'interrupted')),
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE INDEX sessions_project ON sessions (project_id, updated_at);

CREATE TABLE messages (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id  INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    content     TEXT NOT NULL,
    reasoning   TEXT,
    -- Text files attached to a user message: [{ name, path, size, content }].
    attachments TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(attachments)),
    -- streaming | done | cancelled | error | interrupted
    status      TEXT NOT NULL
                CHECK (status IN ('streaming', 'done', 'cancelled', 'error', 'interrupted')),
    error       TEXT,
    -- Assistant messages: provider, model and the metrics the server reported.
    provider_name TEXT,
    model       TEXT,
    metrics     TEXT CHECK (metrics IS NULL OR json_valid(metrics)),
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    finished_at TEXT
) STRICT;

CREATE INDEX messages_session ON messages (session_id, id);

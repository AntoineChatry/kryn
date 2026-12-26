-- data.db v36: duels, one request given to several models, each in its own copy of the project.
CREATE TABLE duels (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id    INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    title         TEXT NOT NULL,
    request       TEXT NOT NULL,
    -- Commit every copy starts from.
    start_commit  TEXT NOT NULL,
    -- The user lets the contestants change the files of their copy without asking.
    autonomous    INTEGER NOT NULL DEFAULT 0,
    -- Command run in each copy after the answer, as `projects.check_command`. NULL: none.
    check_command TEXT CHECK (check_command IS NULL OR json_valid(check_command)),
    -- Number of the contestant whose work was merged.
    winner        INTEGER,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE INDEX duels_project ON duels (project_id, id);

CREATE TABLE contestants (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    duel_id       INTEGER NOT NULL REFERENCES duels (id) ON DELETE CASCADE,
    -- From 1, in the duel.
    number        INTEGER NOT NULL,
    -- NULL: the general assistant.
    agent_id      INTEGER,
    agent_name    TEXT,
    provider_id   INTEGER NOT NULL,
    provider_name TEXT NOT NULL,
    model         TEXT NOT NULL,
    status        TEXT NOT NULL DEFAULT 'waiting'
                  CHECK (status IN ('waiting', 'running', 'checking', 'done', 'error', 'cancelled', 'interrupted')),
    -- Why it could not start or end.
    error         TEXT,
    session_id    INTEGER REFERENCES sessions (id) ON DELETE SET NULL,
    -- Since its last message was sent; what it worked before is in `worked_ms`.
    started_at    TEXT,
    worked_ms     INTEGER NOT NULL DEFAULT 0,
    -- Result of the command.
    check_run     TEXT CHECK (check_run IS NULL OR json_valid(check_run)),
    -- Why the command could not run.
    check_error   TEXT,
    -- How many times it was started or its command asked for: what an older run says late does
    -- not count.
    check_number  INTEGER NOT NULL DEFAULT 0,
    -- Status to go back to once the command has ended.
    before_check  TEXT NOT NULL DEFAULT 'done',
    UNIQUE (duel_id, number)
) STRICT;

CREATE INDEX contestants_session ON contestants (session_id);

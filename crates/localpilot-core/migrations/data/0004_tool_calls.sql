-- data.db v4: tool calls made by the model (docs/DESIGN.md §4.4, §4.7, step 2.1).
-- One row per call, attached to the assistant message that asked for it.

CREATE TABLE tool_calls (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    message_id INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    -- Id given by the server, or made up here: links the call to its result.
    call_id    TEXT NOT NULL,
    tool       TEXT NOT NULL,
    -- As written by the model (a JSON string if it was not valid JSON).
    args       TEXT NOT NULL CHECK (json_valid(args)),
    -- NULL: the call was invalid, nothing was decided.
    risk       TEXT CHECK (risk IN ('read', 'write', 'execute', 'critical')),
    decision   TEXT CHECK (decision IN ('allow', 'deny')),
    decided_by TEXT CHECK (decided_by IN ('policy', 'user')),
    -- 'awaiting' (waiting for the user's decision) is used from step 2.3.
    status     TEXT NOT NULL DEFAULT 'pending'
               CHECK (status IN ('pending', 'awaiting', 'running', 'done', 'error', 'denied', 'cancelled', 'interrupted')),
    -- Output of the tool, or why there is none.
    result     TEXT,
    started_at TEXT,
    ended_at   TEXT
) STRICT;

CREATE INDEX tool_calls_message ON tool_calls (message_id, id);
CREATE INDEX tool_calls_session ON tool_calls (session_id);

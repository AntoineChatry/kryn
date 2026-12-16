-- data.db v14: files of the project that changed during a call to an MCP server.

CREATE TABLE call_files (
    tool_call_id   INTEGER NOT NULL REFERENCES tool_calls (id) ON DELETE CASCADE,
    path           TEXT NOT NULL,
    kind           TEXT NOT NULL CHECK (kind IN ('created', 'changed', 'deleted')),
    -- 0: too large or may hold secrets, its content is not here and cannot be put back.
    kept           INTEGER NOT NULL CHECK (kept IN (0, 1)),
    before_content BLOB,          -- NULL: the file did not exist
    after_content  BLOB,          -- NULL: the file was deleted
    undone_at      TEXT,
    PRIMARY KEY (tool_call_id, path)
) STRICT, WITHOUT ROWID;

-- Whether the files were copied before the call. NULL: not a call that may change them.
ALTER TABLE tool_calls ADD COLUMN copied INTEGER CHECK (copied IN (0, 1));

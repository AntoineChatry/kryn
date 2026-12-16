-- config.db v6: MCP servers (docs/DESIGN.md §4.4, step 4.1).
-- Values of the environment variables are never stored here: `env` holds their names, the
-- values are in the Windows Credential Manager under `secret_ref` (see mcp.rs).

CREATE TABLE mcp_servers (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Begins the names of its tools: never changed.
    name       TEXT NOT NULL COLLATE NOCASE UNIQUE,
    command    TEXT NOT NULL,
    args       TEXT NOT NULL CHECK (json_valid(args)),
    env        TEXT NOT NULL CHECK (json_valid(env)),
    secret_ref TEXT NOT NULL UNIQUE DEFAULT (lower(hex(randomblob(8)))),
    enabled    INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    -- Incremented when the program, its arguments or its variables change: what the user
    -- agreed to before no longer applies.
    revision   INTEGER NOT NULL DEFAULT 1,
    -- Tools of its last start, to choose those of an agent while it is stopped.
    tools      TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(tools)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

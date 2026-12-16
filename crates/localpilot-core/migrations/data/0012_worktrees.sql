-- data.db v12: sessions working in their own copy of the project, and commands allowed in
-- advance (docs/DESIGN.md I11, step 3.2).
-- `worktree`: JSON (git/worktree.rs), NULL when the session works in the project folder.
-- `command`: JSON array, the program then its arguments. Only read at the Autonomous level.

ALTER TABLE sessions ADD COLUMN worktree TEXT CHECK (worktree IS NULL OR json_valid(worktree));

CREATE TABLE allowed_commands (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    command    TEXT NOT NULL CHECK (json_valid(command)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE (project_id, command)
) STRICT;

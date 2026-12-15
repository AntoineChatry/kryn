-- data.db v2: projects (docs/DESIGN.md §4.4, step 1.3).
-- A project is a local folder. Removing a project never touches its files.
-- Paths are compared case-insensitively (Windows file systems are case-insensitive).

CREATE TABLE projects (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    name           TEXT NOT NULL,
    path           TEXT NOT NULL COLLATE NOCASE UNIQUE,
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_opened_at TEXT
) STRICT;

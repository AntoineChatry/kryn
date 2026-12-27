-- data.db v43: folders outside a project that its agents may read, and change if the user says so.
CREATE TABLE project_folders (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  path TEXT NOT NULL COLLATE NOCASE,
  can_write INTEGER NOT NULL DEFAULT 0,
  UNIQUE (project_id, path)
) STRICT;

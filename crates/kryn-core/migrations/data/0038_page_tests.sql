-- data.db v38: tests of the page of a project, kept from what an agent did in the web preview
-- (see `page_tests`), and played again without a model.
CREATE TABLE page_tests (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    -- Page it starts from.
    address    TEXT NOT NULL,
    steps      TEXT NOT NULL CHECK (json_valid(steps)),
    -- Texts the page shows at the end.
    expected   TEXT NOT NULL CHECK (json_valid(expected)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE INDEX page_tests_project ON page_tests (project_id, id);

-- data.db v30: skills of a project the user approved. `folder` is relative to the project,
-- `fingerprint` that of all its files: it applies only while they are the same.
CREATE TABLE approved_skills (
    project_id  INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    folder      TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    PRIMARY KEY (project_id, folder)
) STRICT, WITHOUT ROWID;

-- data.db v7: file changes proposed by the model, permission level (step 2.3).

-- Both versions of the file, to show the change again. No row for the files that hold
-- secrets, see tool_calls.rs.
CREATE TABLE file_changes (
    tool_call_id INTEGER PRIMARY KEY REFERENCES tool_calls (id) ON DELETE CASCADE,
    path         TEXT NOT NULL,
    before_text  TEXT,          -- NULL: the file did not exist
    after_text   TEXT NOT NULL
);

-- readonly | confirm
ALTER TABLE sessions ADD COLUMN permission_level TEXT NOT NULL DEFAULT 'confirm';

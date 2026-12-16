-- data.db v10: accepted changes undone by the user (step 2.7).

ALTER TABLE file_changes ADD COLUMN undone_at TEXT;

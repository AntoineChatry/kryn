-- config.db v11: Antigravity, driven through its own program (docs/DESIGN.md §11).
-- A new column, as in v9: the CHECK goes with it.

ALTER TABLE providers ADD COLUMN api TEXT NOT NULL DEFAULT 'openai'
    CHECK (api IN ('ollama', 'openai', 'responses', 'anthropic', 'google', 'antigravity'));
UPDATE providers SET api = kind;
ALTER TABLE providers DROP COLUMN kind;
ALTER TABLE providers RENAME COLUMN api TO kind;

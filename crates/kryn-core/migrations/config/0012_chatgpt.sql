-- config.db v12: the models of OpenAI with the ChatGPT plan of the user (docs/DESIGN.md §11).
-- A new column, as in v9: the CHECK goes with it.

ALTER TABLE providers ADD COLUMN api TEXT NOT NULL DEFAULT 'openai'
    CHECK (api IN ('ollama', 'openai', 'responses', 'anthropic', 'google', 'antigravity', 'chatgpt'));
UPDATE providers SET api = kind;
ALTER TABLE providers DROP COLUMN kind;
ALTER TABLE providers RENAME COLUMN api TO kind;

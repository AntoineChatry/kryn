-- config.db v9: connectors of OpenAI, Anthropic and Google (docs/DESIGN.md, step 4.4).
-- A new column instead of a new table: deleting the old table would delete, by cascade,
-- the settings of the models and the models of the agents. The CHECK goes with its column.

ALTER TABLE providers ADD COLUMN api TEXT NOT NULL DEFAULT 'openai'
    CHECK (api IN ('ollama', 'openai', 'responses', 'anthropic', 'google'));
UPDATE providers SET api = kind;
ALTER TABLE providers DROP COLUMN kind;
ALTER TABLE providers RENAME COLUMN api TO kind;

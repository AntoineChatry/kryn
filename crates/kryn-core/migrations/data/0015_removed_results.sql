-- data.db v15: old results of tools no longer sent to the model, to make room in its context.
-- The result itself stays. Kept, so that the beginning of the conversation does not change again.
ALTER TABLE tool_calls ADD COLUMN removed_at TEXT;

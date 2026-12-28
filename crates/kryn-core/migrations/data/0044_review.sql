-- data.db v44: at the Auto level, the model that let a command run without asking, and why
-- (`{ model, reason }`). NULL: nothing was reviewed, or the user was asked.
ALTER TABLE tool_calls ADD COLUMN review TEXT;

-- data.db v5: tool calls confirmed by the user (docs/DESIGN.md §4.7, step 2.2).

-- Canonical path relative to the project, with "/" separators; NULL: not a path.
ALTER TABLE tool_calls ADD COLUMN target TEXT;
-- Why the user was asked.
ALTER TABLE tool_calls ADD COLUMN reason TEXT;
-- What the user allowed: this call, this target until the end of the session, or this
-- call with the values hidden. NULL: the user was not asked, or refused.
ALTER TABLE tool_calls ADD COLUMN scope TEXT CHECK (scope IN ('once', 'session', 'masked'));

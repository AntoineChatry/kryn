-- data.db v11: agent of a session (docs/DESIGN.md D3, step 3.1).
-- A copy made when the session is created, as JSON: later changes of the agent do not
-- change the sessions it started. NULL: the general assistant.

ALTER TABLE sessions ADD COLUMN agent TEXT CHECK (agent IS NULL OR json_valid(agent));

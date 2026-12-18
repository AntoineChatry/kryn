-- data.db v23: an agent that was asked may ask others. `root_id` is the session of the user
-- at the top, whose folder, level and agreements hold for all of them; `root_call`, its call
-- from which everything started. `parent_id` and `parent_call` stay those of the direct request.
ALTER TABLE sessions ADD COLUMN root_id INTEGER REFERENCES sessions (id) ON DELETE CASCADE;
ALTER TABLE sessions ADD COLUMN root_call INTEGER REFERENCES tool_calls (id) ON DELETE CASCADE;
UPDATE sessions SET root_id = parent_id, root_call = parent_call;
CREATE INDEX sessions_root ON sessions (root_id);
CREATE INDEX sessions_root_call ON sessions (root_call);

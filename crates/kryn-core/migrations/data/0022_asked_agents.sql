-- data.db v22: an agent asks another one (tool ask_agent). The conversation of the other one is
-- a session of its own, linked to the call and deleted with it. It works in the folder of the
-- session that asked, and never with more rights.
ALTER TABLE sessions ADD COLUMN parent_id INTEGER REFERENCES sessions (id) ON DELETE CASCADE;
ALTER TABLE sessions ADD COLUMN parent_call INTEGER REFERENCES tool_calls (id) ON DELETE CASCADE;
CREATE INDEX sessions_parent ON sessions (parent_id);
CREATE INDEX sessions_parent_call ON sessions (parent_call);

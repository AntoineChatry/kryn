-- data.db v17: tools of MCP servers given to a session without agent (the general assistant),
-- copied from the setting when the session was created. JSON list, NULL: none.
ALTER TABLE sessions ADD COLUMN mcp_tools TEXT CHECK (mcp_tools IS NULL OR json_valid(mcp_tools));

-- config.db v7: remote MCP servers.
-- With an address, there is no program: `command` is empty, and `env` holds the names of
-- the HTTP headers. Their values are stored like those of the environment variables.

ALTER TABLE mcp_servers ADD COLUMN url TEXT;

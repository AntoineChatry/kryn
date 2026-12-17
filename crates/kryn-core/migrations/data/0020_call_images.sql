-- data.db v20: images returned by an MCP server with the result of a call (bytes, not base64).
CREATE TABLE call_images (
    tool_call_id INTEGER NOT NULL REFERENCES tool_calls (id) ON DELETE CASCADE,
    position     INTEGER NOT NULL,
    mime         TEXT NOT NULL,
    data         BLOB NOT NULL,
    PRIMARY KEY (tool_call_id, position)
);

-- data.db v6: address of the server the user agreed to send a file to (step 2.2).
-- An agreement is given for this server only, see tool_calls.rs.

ALTER TABLE tool_calls ADD COLUMN destination TEXT;

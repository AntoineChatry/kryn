-- data.db v32: what is written in the message box of a session and not sent yet, to find it again
-- after a restart. Apart from the messages: no model, export nor search reads it.
CREATE TABLE unsent_messages (
    session_id  INTEGER PRIMARY KEY REFERENCES sessions (id) ON DELETE CASCADE,
    text        TEXT NOT NULL,
    -- [{ name, path, size, mime }]: the files are read when the message is sent.
    attachments TEXT NOT NULL CHECK (json_valid(attachments))
) STRICT;

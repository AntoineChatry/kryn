-- data.db v37: answers of a model that took over from that of the session for one message (see
-- `sessions::with_model`). What they may quote from a secret file is not given back to another server.
ALTER TABLE messages ADD COLUMN relayed INTEGER NOT NULL DEFAULT 0 CHECK (relayed IN (0, 1));

-- data.db v24: who gave an answer, when it is not the agent of the session: the user chose
-- another one for a message (`@name`). JSON: id and name.
ALTER TABLE messages ADD COLUMN agent TEXT;

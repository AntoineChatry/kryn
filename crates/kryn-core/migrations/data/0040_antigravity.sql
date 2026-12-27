-- data.db v40: conversations held by Antigravity (docs/DESIGN.md §11).
-- Its own id of the conversation, empty until the first message; NULL: a conversation of Kryn.

ALTER TABLE sessions ADD COLUMN agy TEXT;

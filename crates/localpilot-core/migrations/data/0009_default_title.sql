-- data.db v9: the default title of a session is now stored in English (and translated by
-- the interface).
UPDATE sessions SET title = 'New session' WHERE title = 'Nouvelle session';

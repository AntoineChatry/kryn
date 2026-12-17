-- data.db v19: images attached to a message of the user, apart from the JSON of its
-- attachments (bytes, not base64). `position`: its place in `messages.attachments`.
CREATE TABLE message_images (
    message_id INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    position   INTEGER NOT NULL,
    data       BLOB NOT NULL,
    PRIMARY KEY (message_id, position)
);

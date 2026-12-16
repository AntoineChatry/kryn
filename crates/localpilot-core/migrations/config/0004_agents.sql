-- config.db v4: agents (docs/DESIGN.md §4.4, step 3.1).
-- `preset` names the preset a row comes from (it can be changed, not deleted), NULL for an
-- agent of the user. Without a provider, `model` means nothing: no model of its own.

CREATE TABLE agents (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    name             TEXT NOT NULL COLLATE NOCASE UNIQUE,
    role             TEXT NOT NULL,
    description      TEXT NOT NULL,
    system_prompt    TEXT NOT NULL,
    provider_id      INTEGER REFERENCES providers (id) ON DELETE SET NULL,
    model            TEXT,
    tools            TEXT NOT NULL CHECK (json_valid(tools)),
    permission_level TEXT NOT NULL CHECK (permission_level IN ('readonly', 'confirm')),
    preset           TEXT UNIQUE,
    updated_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

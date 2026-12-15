-- config.db v2: model providers (docs/DESIGN.md §4.4, §4.5, step 1.4).
-- API keys are never stored here: `secret_ref` names an entry of the Windows
-- Credential Manager (see secrets.rs), NULL when the provider has no key.

CREATE TABLE providers (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    kind       TEXT NOT NULL CHECK (kind IN ('ollama', 'openai')),
    name       TEXT NOT NULL COLLATE NOCASE UNIQUE,
    base_url   TEXT NOT NULL,
    secret_ref TEXT,
    enabled    INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    extra      TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(extra)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

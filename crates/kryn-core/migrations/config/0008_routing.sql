-- config.db v8: model proposed for each type of task, the role of the agent (step 4.3).

CREATE TABLE routing (
    role        TEXT PRIMARY KEY,
    provider_id INTEGER NOT NULL REFERENCES providers (id) ON DELETE CASCADE,
    model       TEXT NOT NULL
) STRICT;

-- config.db v3: generation parameters per model (docs/DESIGN.md §4.5, step 1.6).
-- `params` holds only the values the user set; a missing key means "server default".

CREATE TABLE model_params (
    provider_id INTEGER NOT NULL REFERENCES providers (id) ON DELETE CASCADE,
    model       TEXT NOT NULL,
    params      TEXT NOT NULL CHECK (json_valid(params)),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (provider_id, model)
) STRICT;

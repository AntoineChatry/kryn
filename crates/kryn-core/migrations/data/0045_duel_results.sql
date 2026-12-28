-- data.db v45: what each contestant had done when the user kept one, for the ranking of the models.
-- It does not change afterwards, and outlives the duel.
CREATE TABLE duel_results (
    -- Of a duel that may be deleted.
    duel_id       INTEGER NOT NULL,
    number        INTEGER NOT NULL,
    project_id    INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    provider_id   INTEGER NOT NULL,
    provider_name TEXT NOT NULL,
    model         TEXT NOT NULL,
    kept          INTEGER NOT NULL,
    -- NULL: no check, or it did not go to its end.
    passed        INTEGER,
    worked_ms     INTEGER NOT NULL,
    -- As `contestants.uses`. NULL: unknown.
    uses          TEXT CHECK (uses IS NULL OR json_valid(uses)),
    PRIMARY KEY (duel_id, number)
) STRICT;

CREATE INDEX duel_results_project ON duel_results (project_id, duel_id);

-- What its answer to the request used: what the user asks it later is not in it.
ALTER TABLE contestants ADD COLUMN uses TEXT CHECK (uses IS NULL OR json_valid(uses));

INSERT INTO duel_results (duel_id, number, project_id, provider_id, provider_name, model, kept, passed, worked_ms)
SELECT d.id, c.number, d.project_id, c.provider_id, c.provider_name, c.model, c.number = d.winner,
       CASE WHEN c.check_run ->> 'ending' <> 'stopped' THEN c.check_run ->> 'passed' END, c.worked_ms
FROM contestants c JOIN duels d ON d.id = c.duel_id
WHERE d.winner IS NOT NULL
  AND (c.number = d.winner OR c.status = 'done' OR (c.status = 'checking' AND c.before_check = 'done'));

-- data.db v13: plans and their tasks (docs/DESIGN.md §5.7, step 3.4).
-- Agents and providers live in config.db: their names are copied, as in `sessions`.

CREATE TABLE plans (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id    INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    title         TEXT NOT NULL,
    -- What the user asked.
    request       TEXT NOT NULL,
    -- draft: waits for the user | approved: its tasks start when they can | stopped | refused
    status        TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'approved', 'stopped', 'refused')),
    -- The user lets the tasks change the files of their copy without asking.
    autonomous    INTEGER NOT NULL DEFAULT 0,
    -- Session of the planner.
    session_id    INTEGER REFERENCES sessions (id) ON DELETE SET NULL,
    -- Agents the planner can choose from, with the model of each:
    -- [{ id, name, providerId, providerName, model }].
    agents        TEXT NOT NULL CHECK (json_valid(agents)),
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE INDEX plans_project ON plans (project_id, id);
CREATE INDEX plans_session ON plans (session_id);

CREATE TABLE tasks (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    plan_id       INTEGER NOT NULL REFERENCES plans (id) ON DELETE CASCADE,
    -- From 1, in the plan.
    number        INTEGER NOT NULL,
    title         TEXT NOT NULL,
    instructions  TEXT NOT NULL,
    agent_id      INTEGER NOT NULL,
    agent_name    TEXT NOT NULL,
    provider_id   INTEGER NOT NULL,
    provider_name TEXT NOT NULL,
    model         TEXT NOT NULL,
    -- Numbers of other tasks of the plan.
    depends_on    TEXT NOT NULL CHECK (json_valid(depends_on)),
    -- Once started, the states are those of its session.
    status        TEXT NOT NULL DEFAULT 'waiting'
                  CHECK (status IN ('waiting', 'running', 'done', 'error', 'cancelled', 'interrupted')),
    -- Why it could not start or end; the errors of an answer are in its session.
    error         TEXT,
    session_id    INTEGER REFERENCES sessions (id) ON DELETE SET NULL,
    started_at    TEXT,
    ended_at      TEXT,
    UNIQUE (plan_id, number)
) STRICT;

CREATE INDEX tasks_session ON tasks (session_id);

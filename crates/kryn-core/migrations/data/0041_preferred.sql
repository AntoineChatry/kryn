-- data.db v41: agent and model proposed first in a project, chosen by the user.
-- Agents and providers are in config.db: no foreign key, cleared when one is deleted.
ALTER TABLE projects ADD COLUMN preferred_agent_id INTEGER;
ALTER TABLE projects ADD COLUMN preferred_provider_id INTEGER;
ALTER TABLE projects ADD COLUMN preferred_model TEXT;

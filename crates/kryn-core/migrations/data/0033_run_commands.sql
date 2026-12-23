-- Commands of a project that the user launches in a terminal: JSON list of command lines.
ALTER TABLE projects ADD COLUMN run_commands TEXT CHECK (run_commands IS NULL OR json_valid(run_commands));

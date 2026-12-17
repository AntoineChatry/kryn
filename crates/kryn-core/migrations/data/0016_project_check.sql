-- data.db v16: command that checks the project (tests, build…), chosen by the user, as JSON.
ALTER TABLE projects ADD COLUMN check_command TEXT CHECK (check_command IS NULL OR json_valid(check_command));

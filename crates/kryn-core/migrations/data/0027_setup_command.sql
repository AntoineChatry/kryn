-- data.db v27: command typed in a terminal opened in each new copy of the project (npm install…).
ALTER TABLE projects ADD COLUMN setup_command TEXT;

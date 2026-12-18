-- data.db v21: content of .kryn/project.toml the user approved; it applies only while the file is the same.
ALTER TABLE projects ADD COLUMN approved_project_file TEXT;

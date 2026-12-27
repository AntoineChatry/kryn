-- data.db v42: a project whose text only goes to models of this computer or the local network.
ALTER TABLE projects ADD COLUMN local_only INTEGER NOT NULL DEFAULT 0;

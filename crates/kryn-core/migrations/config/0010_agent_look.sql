-- config.db v10: how an agent is shown, chosen by the user. NULL: from its role.

ALTER TABLE agents ADD COLUMN icon TEXT;
ALTER TABLE agents ADD COLUMN color TEXT;
-- Small PNG image as a data URL, in place of the icon.
ALTER TABLE agents ADD COLUMN image TEXT;

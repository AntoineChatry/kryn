-- config.db v5: answers generated at the same time by a provider (docs/DESIGN.md, step 3.3).
-- NULL: the default of the application, which depends on the address.

ALTER TABLE providers ADD COLUMN max_parallel INTEGER CHECK (max_parallel BETWEEN 1 AND 32);

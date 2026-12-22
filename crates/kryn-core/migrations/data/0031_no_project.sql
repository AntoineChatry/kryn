-- data.db v31: conversations without a project (`project_id` NULL).
--
-- Only the constraint is taken away, no row is touched. The table must never be made again:
-- foreign keys are on, and dropping it would delete the messages with it.
ALTER TABLE sessions ALTER COLUMN project_id DROP NOT NULL;

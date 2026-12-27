-- data.db v39: the test starts once what the browser keeps for its sites is erased (sign-ins included).
ALTER TABLE page_tests ADD COLUMN fresh INTEGER NOT NULL DEFAULT 0 CHECK (fresh IN (0, 1));

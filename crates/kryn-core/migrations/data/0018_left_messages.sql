-- data.db v18: messages the user started again before ("start again from here"). Hidden from
-- the conversation and from what the model gets; kept for the logs and the use of the models.
ALTER TABLE messages ADD COLUMN left_at TEXT;

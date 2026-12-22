-- data.db v26: sessions put to sleep until a time (UTC, ISO 8601), hidden under the list until then.
ALTER TABLE sessions ADD COLUMN snoozed_until TEXT;

-- data.db v8: reasoning blocks to give back to the server with the tool calls they led to.

-- {"destination": base URL, "items": [...]}: opaque items (OpenRouter `reasoning_details`),
-- only sent to the server and model they come from.
ALTER TABLE messages ADD COLUMN reasoning_details TEXT;

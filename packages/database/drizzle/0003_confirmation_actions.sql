ALTER TABLE confirmations ADD COLUMN tool_name TEXT NOT NULL DEFAULT '';
ALTER TABLE confirmations ADD COLUMN input_json TEXT NOT NULL DEFAULT '{}';

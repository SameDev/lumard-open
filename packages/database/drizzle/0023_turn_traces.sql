ALTER TABLE messages ADD COLUMN turn_id TEXT;
ALTER TABLE tool_calls ADD COLUMN turn_id TEXT;
CREATE INDEX idx_messages_turn_id ON messages(turn_id);
CREATE INDEX idx_tool_calls_turn_id ON tool_calls(turn_id);

CREATE TABLE message_feedback (
  message_id TEXT PRIMARY KEY NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  verdict TEXT NOT NULL CHECK (verdict IN ('useful', 'incorrect')),
  updated_at TEXT NOT NULL
);

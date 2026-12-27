CREATE TABLE notification_feedback (
  event_id TEXT PRIMARY KEY NOT NULL REFERENCES events(id) ON DELETE CASCADE,
  verdict TEXT NOT NULL CHECK (verdict IN ('useful', 'later', 'irrelevant')),
  updated_at TEXT NOT NULL
);

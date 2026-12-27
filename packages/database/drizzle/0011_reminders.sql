CREATE TABLE reminders (
  id TEXT PRIMARY KEY NOT NULL,
  text TEXT NOT NULL,
  due_at TEXT NOT NULL,
  created_at TEXT NOT NULL,
  delivered_at TEXT,
  cancelled_at TEXT,
  source_session_id TEXT
);

CREATE INDEX reminders_pending_due ON reminders (due_at) WHERE delivered_at IS NULL AND cancelled_at IS NULL;

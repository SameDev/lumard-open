CREATE TABLE intent_samples (
  id TEXT PRIMARY KEY NOT NULL,
  message_id TEXT,
  session_id TEXT,
  channel TEXT NOT NULL,
  text TEXT NOT NULL,
  label TEXT,
  label_source TEXT NOT NULL,
  predicted_label TEXT,
  predicted_confidence REAL,
  model_version TEXT,
  review_status TEXT NOT NULL DEFAULT 'pending',
  created_at TEXT NOT NULL,
  reviewed_at TEXT
);

CREATE UNIQUE INDEX intent_samples_message ON intent_samples (message_id) WHERE message_id IS NOT NULL;
CREATE INDEX intent_samples_review ON intent_samples (review_status, created_at);

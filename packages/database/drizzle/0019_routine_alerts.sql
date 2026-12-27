CREATE TABLE routine_alerts (
  id TEXT PRIMARY KEY NOT NULL,
  title TEXT NOT NULL,
  message TEXT NOT NULL,
  time_of_day TEXT NOT NULL,
  weekdays INTEGER NOT NULL CHECK (weekdays BETWEEN 1 AND 127),
  enabled INTEGER NOT NULL DEFAULT 1,
  skip_date TEXT,
  last_fired_date TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

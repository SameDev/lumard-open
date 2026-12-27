CREATE TABLE focus_sessions (
  id TEXT PRIMARY KEY NOT NULL,
  goal TEXT NOT NULL,
  project_id TEXT REFERENCES projects(id) ON DELETE SET NULL,
  preset TEXT NOT NULL CHECK (preset IN ('deep', 'admin', 'study', 'custom')),
  focus_minutes INTEGER NOT NULL,
  short_break_minutes INTEGER NOT NULL,
  long_break_minutes INTEGER NOT NULL,
  cycles_total INTEGER NOT NULL,
  cycle INTEGER NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('focusing', 'short_break', 'long_break', 'paused', 'ended', 'cancelled', 'expired')),
  resume_state TEXT CHECK (resume_state IN ('focusing', 'short_break', 'long_break')),
  phase_ends_at TEXT,
  remaining_secs INTEGER,
  deadline_at TEXT,
  deadline_warned_at TEXT,
  started_at TEXT NOT NULL,
  ended_at TEXT,
  outcome TEXT CHECK (outcome IN ('completed', 'partial', 'blocked', 'abandoned')),
  note TEXT,
  next_step TEXT,
  outbox_json TEXT NOT NULL DEFAULT '[]',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE INDEX focus_sessions_state_idx ON focus_sessions (state);
CREATE INDEX focus_sessions_project_idx ON focus_sessions (project_id, ended_at);

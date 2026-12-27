CREATE TABLE adaptive_memories (
  id TEXT PRIMARY KEY,
  scope TEXT NOT NULL CHECK (scope IN ('global', 'project')),
  project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK (kind IN ('preference', 'context')),
  content TEXT NOT NULL,
  content_key TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('candidate', 'active', 'dismissed')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  last_seen_at TEXT NOT NULL,
  CHECK ((scope = 'project') = (project_id IS NOT NULL))
);
CREATE UNIQUE INDEX adaptive_memories_identity_idx ON adaptive_memories(scope, COALESCE(project_id, ''), content_key);
CREATE INDEX adaptive_memories_status_idx ON adaptive_memories(status, scope);

CREATE TABLE adaptive_memory_sources (
  memory_id TEXT NOT NULL REFERENCES adaptive_memories(id) ON DELETE CASCADE,
  message_id TEXT NOT NULL,
  session_id TEXT NOT NULL,
  evidence TEXT NOT NULL,
  created_at TEXT NOT NULL,
  PRIMARY KEY (memory_id, message_id)
);

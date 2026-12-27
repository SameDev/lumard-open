CREATE TABLE project_files (
  id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT NOT NULL,
  file_name TEXT NOT NULL,
  storage_path TEXT NOT NULL,
  size_bytes INTEGER NOT NULL,
  mime_type TEXT,
  created_at TEXT NOT NULL
);

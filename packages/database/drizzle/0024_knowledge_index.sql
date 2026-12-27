CREATE TABLE knowledge_sources (
  id TEXT PRIMARY KEY NOT NULL,
  name TEXT NOT NULL,
  path TEXT NOT NULL UNIQUE,
  source_kind TEXT NOT NULL CHECK (source_kind IN ('project', 'obsidian', 'custom')),
  enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  indexed_at TEXT,
  graph_path TEXT,
  created_at TEXT NOT NULL
);

CREATE TABLE knowledge_files (
  id TEXT PRIMARY KEY NOT NULL,
  source_id TEXT NOT NULL REFERENCES knowledge_sources(id) ON DELETE CASCADE,
  relative_path TEXT NOT NULL,
  content_hash TEXT NOT NULL,
  modified_at TEXT NOT NULL,
  UNIQUE (source_id, relative_path)
);
CREATE INDEX idx_knowledge_files_source ON knowledge_files(source_id);

CREATE TABLE knowledge_chunks (
  id TEXT PRIMARY KEY NOT NULL,
  file_id TEXT NOT NULL REFERENCES knowledge_files(id) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL,
  section TEXT NOT NULL,
  start_line INTEGER NOT NULL,
  end_line INTEGER NOT NULL,
  content TEXT NOT NULL,
  UNIQUE (file_id, ordinal)
);
CREATE INDEX idx_knowledge_chunks_file ON knowledge_chunks(file_id);

CREATE VIRTUAL TABLE knowledge_chunks_fts USING fts5(
  source_id UNINDEXED,
  file_id UNINDEXED,
  chunk_id UNINDEXED,
  path UNINDEXED,
  section,
  content
);

CREATE TRIGGER knowledge_chunks_fts_ai AFTER INSERT ON knowledge_chunks BEGIN
  INSERT INTO knowledge_chunks_fts(source_id, file_id, chunk_id, path, section, content)
  SELECT knowledge_files.source_id, new.file_id, new.id, knowledge_files.relative_path, new.section, new.content
  FROM knowledge_files WHERE knowledge_files.id = new.file_id;
END;
CREATE TRIGGER knowledge_chunks_fts_ad AFTER DELETE ON knowledge_chunks BEGIN
  DELETE FROM knowledge_chunks_fts WHERE chunk_id = old.id;
END;
CREATE TRIGGER knowledge_chunks_fts_au AFTER UPDATE ON knowledge_chunks BEGIN
  DELETE FROM knowledge_chunks_fts WHERE chunk_id = old.id;
  INSERT INTO knowledge_chunks_fts(source_id, file_id, chunk_id, path, section, content)
  SELECT knowledge_files.source_id, new.file_id, new.id, knowledge_files.relative_path, new.section, new.content
  FROM knowledge_files WHERE knowledge_files.id = new.file_id;
END;

CREATE TABLE knowledge_embeddings (
  chunk_id TEXT NOT NULL REFERENCES knowledge_chunks(id) ON DELETE CASCADE,
  model TEXT NOT NULL,
  dimensions INTEGER NOT NULL,
  vector BLOB NOT NULL,
  PRIMARY KEY (chunk_id, model)
);
CREATE INDEX idx_knowledge_embeddings_model ON knowledge_embeddings(model);

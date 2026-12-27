CREATE VIRTUAL TABLE memories_fts USING fts5(
  category,
  title,
  content,
  content='memories'
);

INSERT INTO memories_fts(rowid, category, title, content)
SELECT rowid, category, title, content FROM memories;

CREATE TRIGGER memories_fts_ai AFTER INSERT ON memories BEGIN
  INSERT INTO memories_fts(rowid, category, title, content)
  VALUES (new.rowid, new.category, new.title, new.content);
END;

CREATE TRIGGER memories_fts_ad AFTER DELETE ON memories BEGIN
  INSERT INTO memories_fts(memories_fts, rowid, category, title, content)
  VALUES ('delete', old.rowid, old.category, old.title, old.content);
END;

CREATE TRIGGER memories_fts_au AFTER UPDATE ON memories BEGIN
  INSERT INTO memories_fts(memories_fts, rowid, category, title, content)
  VALUES ('delete', old.rowid, old.category, old.title, old.content);
  INSERT INTO memories_fts(rowid, category, title, content)
  VALUES (new.rowid, new.category, new.title, new.content);
END;

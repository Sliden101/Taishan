CREATE TABLE IF NOT EXISTS library (
  username TEXT NOT NULL REFERENCES users(username) ON DELETE CASCADE,
  key TEXT NOT NULL,
  plugin_id TEXT NOT NULL,
  path TEXT NOT NULL,
  title TEXT NOT NULL,
  author TEXT,
  cover TEXT,
  chapter_count INTEGER NOT NULL,
  added_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  in_library INTEGER NOT NULL,
  library_updated_at INTEGER NOT NULL,
  PRIMARY KEY (username, key)
);

CREATE INDEX IF NOT EXISTS library_username ON library(username);

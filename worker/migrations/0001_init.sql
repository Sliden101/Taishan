PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS users (
  username TEXT PRIMARY KEY,
  password_salt TEXT NOT NULL,
  password_hash TEXT NOT NULL,
  password_iterations INTEGER NOT NULL,
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
  token_hash TEXT PRIMARY KEY,
  username TEXT NOT NULL REFERENCES users(username) ON DELETE CASCADE,
  created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS sessions_username ON sessions(username);

CREATE TABLE IF NOT EXISTS progress (
  username TEXT NOT NULL REFERENCES users(username) ON DELETE CASCADE,
  novel_id TEXT NOT NULL,
  chapter INTEGER NOT NULL,
  offset REAL NOT NULL,
  updated_at INTEGER NOT NULL,
  device TEXT NOT NULL,
  PRIMARY KEY (username, novel_id)
);

CREATE INDEX IF NOT EXISTS progress_username ON progress(username);

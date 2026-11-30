-- Sessions now expire 30 days after creation. Older rows recorded created_at in
-- milliseconds; normalize those to Unix seconds so expires_at uses one unit.
ALTER TABLE sessions ADD COLUMN expires_at INTEGER NOT NULL DEFAULT 0;

UPDATE sessions
SET created_at = created_at / 1000
WHERE created_at > 100000000000;

UPDATE sessions
SET expires_at = created_at + 2592000;

CREATE INDEX IF NOT EXISTS sessions_expires_at ON sessions(expires_at);

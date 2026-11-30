-- Choumai schema v4 (Phase 4): real launches.
-- marker: the VNL_SESSION value the game's processes carry (used to reattach after a restart).
-- exit_code / error: why a session failed. log_path: the game's captured stdout/stderr.
ALTER TABLE sessions ADD COLUMN marker TEXT;
ALTER TABLE sessions ADD COLUMN exit_code INTEGER;
ALTER TABLE sessions ADD COLUMN error TEXT;
ALTER TABLE sessions ADD COLUMN log_path TEXT;
CREATE INDEX sessions_running ON sessions(status) WHERE status = 'running';

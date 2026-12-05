-- Schema v8 (0.3.0): sessions belong to a game; the install is optional.
-- Manual sessions (played elsewhere, before Choumai) can exist for games without
-- an install. Edited sessions are stamped. SQLite can't change a column's
-- constraints in place, so the table is rebuilt; nothing references sessions.
--
-- game_id comes from the session's install. A session whose install is gone
-- would get NULL and make this migration fail (it runs in one transaction, after
-- the premigrate backup), so no session is ever dropped silently.
CREATE TABLE sessions_v8 (
  id             INTEGER PRIMARY KEY,
  game_id        INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  install_id     INTEGER REFERENCES installs(id) ON DELETE SET NULL,
  started_at     TEXT NOT NULL,
  last_heartbeat TEXT NOT NULL,
  ended_at       TEXT,
  duration_s     INTEGER NOT NULL DEFAULT 0,
  status         TEXT NOT NULL CHECK (status IN ('running', 'ok', 'recovered', 'failed')),
  marker         TEXT,
  exit_code      INTEGER,
  error          TEXT,
  log_path       TEXT,
  manual         INTEGER NOT NULL DEFAULT 0 CHECK (manual IN (0, 1)),
  edited_at      TEXT
);

INSERT INTO sessions_v8 (id, game_id, install_id, started_at, last_heartbeat, ended_at, duration_s,
                         status, marker, exit_code, error, log_path)
SELECT s.id, i.game_id, s.install_id, s.started_at, s.last_heartbeat, s.ended_at, s.duration_s,
       s.status, s.marker, s.exit_code, s.error, s.log_path
  FROM sessions s LEFT JOIN installs i ON i.id = s.install_id;

DROP TABLE sessions;
ALTER TABLE sessions_v8 RENAME TO sessions;

CREATE INDEX sessions_install_started ON sessions(install_id, started_at);
CREATE INDEX sessions_game_started ON sessions(game_id, started_at);
CREATE INDEX sessions_running ON sessions(status) WHERE status = 'running';

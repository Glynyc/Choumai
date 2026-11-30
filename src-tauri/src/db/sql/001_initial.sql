-- Choumai schema v1.
-- Library tables hold user data. vndb_* tables are a rebuildable cache.
-- Timestamps are RFC 3339 UTC strings ("2026-11-28T16:00:00Z").

-- ── Library ────────────────────────────────────────────────────────────────

-- One row per VN (a VNDB entry, or an unmatched local entry).
CREATE TABLE games (
  id                 INTEGER PRIMARY KEY,
  vndb_id            TEXT UNIQUE,
  title              TEXT NOT NULL,
  original_title     TEXT,
  notes              TEXT NOT NULL DEFAULT '',
  date_added         TEXT NOT NULL,
  vote               INTEGER,
  started            TEXT,
  finished           TEXT,
  default_install_id INTEGER REFERENCES installs(id) ON DELETE SET NULL,
  last_install_id    INTEGER REFERENCES installs(id) ON DELETE SET NULL,
  local_modified_at  TEXT NOT NULL,
  vndb_synced_at     TEXT
);

CREATE TABLE installs (
  id              INTEGER PRIMARY KEY,
  game_id         INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  name            TEXT NOT NULL,
  release_id      TEXT,
  exe_path        TEXT NOT NULL,
  working_dir     TEXT NOT NULL,
  launch_args     TEXT NOT NULL DEFAULT '',
  runner          TEXT NOT NULL DEFAULT 'native' CHECK (runner IN ('native', 'wine', 'umu')),
  prefix_path     TEXT,               -- NULL = shared prefix
  proton_path     TEXT,
  japanese_locale INTEGER NOT NULL DEFAULT 0,
  env_json        TEXT NOT NULL DEFAULT '{}',
  extra_args      TEXT NOT NULL DEFAULT '',
  date_added      TEXT NOT NULL,
  archived        INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX installs_game ON installs(game_id);
CREATE INDEX installs_exe ON installs(exe_path);

CREATE TABLE sessions (
  id             INTEGER PRIMARY KEY,
  install_id     INTEGER NOT NULL REFERENCES installs(id) ON DELETE CASCADE,
  started_at     TEXT NOT NULL,
  last_heartbeat TEXT NOT NULL,
  ended_at       TEXT,
  duration_s     INTEGER NOT NULL DEFAULT 0,
  status         TEXT NOT NULL CHECK (status IN ('running', 'ok', 'recovered', 'failed'))
);
CREATE INDEX sessions_install_started ON sessions(install_id, started_at);

CREATE TABLE labels (
  id            INTEGER PRIMARY KEY,
  name          TEXT NOT NULL UNIQUE COLLATE NOCASE,
  vndb_label_id INTEGER UNIQUE
);

CREATE TABLE game_labels (
  game_id  INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  label_id INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
  PRIMARY KEY (game_id, label_id)
);

-- VNDB rlist status: 0 Unknown, 1 Pending, 2 Obtained, 3 On loan, 4 Deleted.
CREATE TABLE release_ownership (
  release_id        TEXT PRIMARY KEY,
  status            INTEGER NOT NULL CHECK (status BETWEEN 0 AND 4),
  local_modified_at TEXT NOT NULL,
  vndb_synced_at    TEXT
);

CREATE TABLE settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

-- VNDB write-backs that failed and are waiting for the user to retry or discard.
CREATE TABLE vndb_outbox (
  id          INTEGER PRIMARY KEY,
  method      TEXT NOT NULL,
  path        TEXT NOT NULL,
  body_json   TEXT NOT NULL,
  description TEXT NOT NULL,
  created_at  TEXT NOT NULL,
  last_error  TEXT
);

-- ── VNDB cache ─────────────────────────────────────────────────────────────
-- Query columns plus raw_json (the full API object) so every field works offline.

CREATE TABLE vndb_images (
  id         TEXT PRIMARY KEY,        -- cv…, ch…
  url        TEXT NOT NULL,
  local_path TEXT,
  sexual     REAL NOT NULL DEFAULT 0,
  violence   REAL NOT NULL DEFAULT 0,
  width      INTEGER,
  height     INTEGER
);

CREATE TABLE vndb_vns (
  id             TEXT PRIMARY KEY,
  title          TEXT NOT NULL,
  alttitle       TEXT,
  olang          TEXT,
  released       TEXT,
  length_minutes INTEGER,
  rating         REAL,
  image_id       TEXT REFERENCES vndb_images(id),
  raw_json       TEXT NOT NULL,
  fetched_at     TEXT NOT NULL
);

CREATE TABLE vndb_releases (
  id         TEXT PRIMARY KEY,
  title      TEXT NOT NULL,
  released   TEXT,
  minage     INTEGER,
  official   INTEGER,
  patch      INTEGER,
  freeware   INTEGER,
  raw_json   TEXT NOT NULL,
  fetched_at TEXT NOT NULL
);

CREATE TABLE vndb_release_vns (
  release_id TEXT NOT NULL REFERENCES vndb_releases(id) ON DELETE CASCADE,
  vn_id      TEXT NOT NULL,
  rtype      TEXT NOT NULL,           -- complete | partial | trial
  PRIMARY KEY (release_id, vn_id)
);
CREATE INDEX vndb_release_vns_vn ON vndb_release_vns(vn_id);

CREATE TABLE vndb_characters (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  original   TEXT,
  image_id   TEXT REFERENCES vndb_images(id),
  raw_json   TEXT NOT NULL,
  fetched_at TEXT NOT NULL
);

CREATE TABLE vndb_vn_characters (
  vn_id        TEXT NOT NULL,
  character_id TEXT NOT NULL REFERENCES vndb_characters(id) ON DELETE CASCADE,
  role         TEXT NOT NULL,         -- main | primary | side | appears
  spoiler      INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (vn_id, character_id)
);

CREATE TABLE vndb_staff (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  original   TEXT,
  raw_json   TEXT NOT NULL,
  fetched_at TEXT NOT NULL
);

CREATE TABLE vndb_vn_staff (
  vn_id    TEXT NOT NULL,
  staff_id TEXT NOT NULL REFERENCES vndb_staff(id) ON DELETE CASCADE,
  role     TEXT NOT NULL,
  note     TEXT,
  PRIMARY KEY (vn_id, staff_id, role)
);

-- Search responses only (detail data lives in the entity tables above).
CREATE TABLE vndb_cache (
  request_key   TEXT PRIMARY KEY,
  response_json TEXT NOT NULL,
  fetched_at    TEXT NOT NULL
);

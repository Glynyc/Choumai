-- Choumai schema v7: friends (Phase 9). Their public VNDB lists, cached locally and read
-- without any token. Nothing here is ever written to VNDB. VN/release metadata lives in the
-- shared vndb_* cache.
CREATE TABLE friends (
  id           INTEGER PRIMARY KEY,
  vndb_user_id TEXT NOT NULL UNIQUE,   -- u123
  username     TEXT NOT NULL,
  added_at     TEXT NOT NULL,
  fetched_at   TEXT,                   -- last successful refresh
  fetch_error  TEXT                    -- last refresh's error, if it failed
);

-- Their public labels (VNDB IDs 1–7 are the built-in ones: Playing, Finished, …).
CREATE TABLE friend_labels (
  friend_id INTEGER NOT NULL REFERENCES friends(id) ON DELETE CASCADE,
  label_id  INTEGER NOT NULL,
  name      TEXT NOT NULL,
  PRIMARY KEY (friend_id, label_id)
);

-- Their public list entries.
CREATE TABLE friend_entries (
  friend_id   INTEGER NOT NULL REFERENCES friends(id) ON DELETE CASCADE,
  vn_id       TEXT NOT NULL,
  title       TEXT NOT NULL,
  alttitle    TEXT,
  vote        INTEGER,                 -- 10–100
  started     TEXT,
  finished    TEXT,
  labels_json TEXT NOT NULL DEFAULT '[]', -- label IDs
  added       INTEGER,                 -- unix seconds
  lastmod     INTEGER,
  PRIMARY KEY (friend_id, vn_id)
);

-- Releases on their list, if VNDB shows them.
CREATE TABLE friend_releases (
  friend_id  INTEGER NOT NULL REFERENCES friends(id) ON DELETE CASCADE,
  vn_id      TEXT NOT NULL,
  release_id TEXT NOT NULL,
  status     INTEGER NOT NULL CHECK (status BETWEEN 0 AND 4),
  PRIMARY KEY (friend_id, release_id, vn_id)
);

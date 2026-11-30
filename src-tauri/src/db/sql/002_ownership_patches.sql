-- Choumai schema v2 (Phase 3a).
-- * release_ownership: status becomes nullable (NULL = not on my VNDB list, but
--   I still keep notes/DRM/store for it), plus where I got it, DRM and notes.
-- * install_patches: patch releases applied to an install.

CREATE TABLE release_ownership_v2 (
  release_id          TEXT PRIMARY KEY,
  -- VNDB rlist status: 0 Unknown, 1 Pending, 2 Obtained, 3 On loan, 4 Deleted. NULL = not on my list.
  status              INTEGER CHECK (status IS NULL OR status BETWEEN 0 AND 4),
  obtained_from_store TEXT,               -- extlink name (e.g. "jastusa", "steam") or free text
  obtained_from_url   TEXT,
  notes               TEXT NOT NULL DEFAULT '',
  drm                 INTEGER CHECK (drm IS NULL OR drm IN (0, 1)),  -- NULL unknown, 0 DRM-free, 1 DRM
  drm_note            TEXT NOT NULL DEFAULT '',
  local_modified_at   TEXT NOT NULL,
  vndb_synced_at      TEXT
);
INSERT INTO release_ownership_v2 (release_id, status, local_modified_at, vndb_synced_at)
  SELECT release_id, status, local_modified_at, vndb_synced_at FROM release_ownership;
DROP TABLE release_ownership;
ALTER TABLE release_ownership_v2 RENAME TO release_ownership;

CREATE TABLE install_patches (
  install_id       INTEGER NOT NULL REFERENCES installs(id) ON DELETE CASCADE,
  patch_release_id TEXT NOT NULL,
  PRIMARY KEY (install_id, patch_release_id)
);

CREATE INDEX installs_release ON installs(release_id);

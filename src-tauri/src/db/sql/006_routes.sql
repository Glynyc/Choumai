-- Choumai schema v6: route checklists (Phase 7). Local only; VNDB has no route list.
-- `character_id` is set when a route was accepted from a character suggestion, so that
-- character isn't suggested again (even after the route is renamed).
CREATE TABLE routes (
  id           INTEGER PRIMARY KEY,
  game_id      INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  name         TEXT NOT NULL,
  position     INTEGER NOT NULL,
  done         INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
  done_at      TEXT,
  character_id TEXT,
  created_at   TEXT NOT NULL
);
CREATE INDEX routes_game ON routes (game_id, position);

-- Choumai schema v9 (0.5.0): installs that launch through Steam.
-- An install with a Steam app ID is started by Steam (`steam -applaunch <id>`) instead of
-- by its executable; its runner settings (prefix, Proton, environment) are Steam's business.
-- `runner` keeps its three values: its CHECK can't be changed without rebuilding the table.
ALTER TABLE installs ADD COLUMN steam_app_id INTEGER CHECK (steam_app_id IS NULL OR steam_app_id > 0);

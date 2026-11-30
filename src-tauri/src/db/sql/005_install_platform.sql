-- Choumai schema v5: the platform an install is built for (VNDB codes: win, lin, mac, oth).
-- Detected from the launcher when an install is added; editable in Edit install.
ALTER TABLE installs ADD COLUMN platform TEXT NOT NULL DEFAULT 'oth' CHECK (platform IN ('win', 'lin', 'mac', 'oth'));
UPDATE installs SET platform = CASE
  WHEN lower(exe_path) LIKE '%.exe' OR lower(exe_path) LIKE '%.bat' OR lower(exe_path) LIKE '%.msi'
    OR lower(exe_path) LIKE '%.lnk' OR lower(exe_path) LIKE '%.com' THEN 'win'
  WHEN lower(exe_path) LIKE '%.app' OR lower(exe_path) LIKE '%.command' THEN 'mac'
  WHEN runner != 'native' THEN 'win'
  ELSE 'lin'
END;

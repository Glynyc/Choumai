-- Choumai schema v3 (3a fixes): remember why an image download failed, so the
-- UI can show the error with a Retry button instead of a broken image.
ALTER TABLE vndb_images ADD COLUMN download_error TEXT;

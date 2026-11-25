-- Add a separate column for rich HTML descriptions (e.g. Steam's
-- "About This Game" block, which includes embedded images and GIFs).
-- The plain `description` column stays as a short stripped summary used in
-- list/sidebar previews.
ALTER TABLE games ADD COLUMN description_html TEXT;

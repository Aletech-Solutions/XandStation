-- Persist a list of cached screenshot paths per game.
-- Steam returns an in-game screenshots gallery alongside the description; we
-- download the originals into the local image cache so they can be displayed
-- as the game's background and as a thumbnail strip in the details page,
-- fully offline. JSON-encoded array of absolute filesystem paths.
ALTER TABLE games ADD COLUMN screenshots TEXT NOT NULL DEFAULT '[]';

-- Local, display-only cache of enriched metadata for marketplace catalog
-- entries (games that live on a paired vault peer, not in the local library).
--
-- Keyed by the vault game's stable shared UUID so it survives app restarts
-- and, critically, keeps rendering the description / gameplay screenshots
-- while offline once fetched the first time. Nothing here is authoritative
-- game data; it is purely a browsing-experience cache and can be safely
-- discarded/rebuilt at any time.
CREATE TABLE IF NOT EXISTS marketplace_preview_cache (
    id TEXT PRIMARY KEY,
    description TEXT,
    genres TEXT NOT NULL DEFAULT '[]',
    developers TEXT NOT NULL DEFAULT '[]',
    publishers TEXT NOT NULL DEFAULT '[]',
    release_year INTEGER,
    cover_path TEXT,
    hero_path TEXT,
    screenshot_paths TEXT NOT NULL DEFAULT '[]',
    cached_at TEXT NOT NULL
);

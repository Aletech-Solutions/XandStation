-- Migration 0006: controller translation settings
--
-- controller_translation on the games table stores a per-game override:
--   NULL   = inherit the global default (from app_settings)
--   'always' = always start the proxy for this game
--   'never'  = never start the proxy (useful for anti-cheat titles)
ALTER TABLE games ADD COLUMN controller_translation TEXT DEFAULT NULL;

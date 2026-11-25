-- Per-game "controller friendly" flag. Tri-state:
--   NULL = unknown / not yet flagged
--   1    = controller friendly
--   0    = not controller friendly
ALTER TABLE games ADD COLUMN controller_friendly INTEGER DEFAULT NULL;

-- Link a game to an emulator profile and store its ROM path.
-- Both are nullable so existing PC games are unaffected.
ALTER TABLE games ADD COLUMN emulator_profile_id TEXT;
ALTER TABLE games ADD COLUMN rom_path TEXT;

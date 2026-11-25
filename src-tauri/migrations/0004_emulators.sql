-- Installed emulator instances (one row per emulator the user has on disk).
CREATE TABLE IF NOT EXISTS emulators (
    id TEXT PRIMARY KEY NOT NULL,
    definition_id TEXT NOT NULL,
    name TEXT NOT NULL,
    install_dir TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- Launchable configs bound to an installed emulator.
-- kind: 'builtin' (resolved via regex at launch) or 'custom' (explicit exe path).
CREATE TABLE IF NOT EXISTS emulator_profiles (
    id TEXT PRIMARY KEY NOT NULL,
    emulator_id TEXT NOT NULL REFERENCES emulators(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('builtin', 'custom')),
    built_in_profile_id TEXT,
    name TEXT NOT NULL,
    executable_path TEXT,
    arguments_template TEXT NOT NULL DEFAULT '',
    working_directory TEXT,
    platforms TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_emulator_profiles_emulator_id ON emulator_profiles(emulator_id);

-- Master database schema for engine/user profiles and shared emulators.
-- Runs against master.db, NOT the per-profile databases.

CREATE TABLE IF NOT EXISTS engine_profiles (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    subtitle TEXT,
    icon_path TEXT,
    db_filename TEXT NOT NULL UNIQUE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS user_profiles (
    id TEXT PRIMARY KEY NOT NULL,
    engine_profile_id TEXT NOT NULL REFERENCES engine_profiles(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    avatar_path TEXT,
    is_default INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_user_profiles_engine ON user_profiles(engine_profile_id);

-- Emulators and emulator_profiles tables are identical to the ones
-- in 0004_emulators.sql but live in master.db so they are shared.
CREATE TABLE IF NOT EXISTS emulators (
    id TEXT PRIMARY KEY NOT NULL,
    definition_id TEXT NOT NULL,
    name TEXT NOT NULL,
    install_dir TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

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

-- Global app_settings (API keys, etc.) shared across profiles.
CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

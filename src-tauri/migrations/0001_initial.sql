CREATE TABLE IF NOT EXISTS games (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    description TEXT,
    cover_image_path TEXT,
    hero_image_path TEXT,
    icon_path TEXT,
    install_directory TEXT,
    executable_path TEXT NOT NULL,
    launch_arguments TEXT,
    working_directory TEXT,
    platform TEXT NOT NULL DEFAULT 'PC',
    genres TEXT NOT NULL DEFAULT '[]',
    developers TEXT NOT NULL DEFAULT '[]',
    publishers TEXT NOT NULL DEFAULT '[]',
    release_year INTEGER,
    play_time_seconds INTEGER NOT NULL DEFAULT 0,
    last_played_at TEXT,
    is_favorite INTEGER NOT NULL DEFAULT 0,
    sort_title TEXT,
    notes TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS launch_scripts (
    id TEXT PRIMARY KEY NOT NULL,
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    script_type TEXT NOT NULL CHECK(script_type IN ('pre_launch', 'post_exit')),
    name TEXT NOT NULL,
    command TEXT NOT NULL,
    arguments TEXT,
    working_directory TEXT,
    run_on_error INTEGER NOT NULL DEFAULT 0,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS metadata_cache (
    id TEXT PRIMARY KEY NOT NULL,
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    provider TEXT NOT NULL,
    external_id TEXT NOT NULL,
    raw_json TEXT NOT NULL,
    fetched_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS launch_history (
    id TEXT PRIMARY KEY NOT NULL,
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    started_at TEXT NOT NULL,
    ended_at TEXT,
    exit_code INTEGER,
    pre_script_log TEXT,
    post_script_log TEXT,
    error_message TEXT
);

CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_launch_scripts_game_id ON launch_scripts(game_id);
CREATE INDEX IF NOT EXISTS idx_metadata_cache_game_id ON metadata_cache(game_id);
CREATE INDEX IF NOT EXISTS idx_launch_history_game_id ON launch_history(game_id);

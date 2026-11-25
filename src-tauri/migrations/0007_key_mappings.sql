-- Migration 0007: per-game gamepad-to-keyboard mapping profiles
CREATE TABLE IF NOT EXISTS key_mappings (
    id          TEXT PRIMARY KEY NOT NULL,
    game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    gamepad_input TEXT NOT NULL,
    keyboard_key  TEXT NOT NULL,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

CREATE INDEX IF NOT EXISTS idx_key_mappings_game_id ON key_mappings(game_id);

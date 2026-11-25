-- XandVault integration: track whether a game's files are local or archived
-- to a cold-storage vault node, and remember the vault-side identifiers.
--   storage_status: 'local' | 'archived' | 'transferring'
--   vault_game_id:  shared game id used by the vault node catalog
--   vault_peer_id:  vault peer holding the files when archived
ALTER TABLE games ADD COLUMN storage_status TEXT NOT NULL DEFAULT 'local';
ALTER TABLE games ADD COLUMN vault_game_id TEXT;
ALTER TABLE games ADD COLUMN vault_peer_id TEXT;

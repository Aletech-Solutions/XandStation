import { convertFileSrc } from '@tauri-apps/api/core';

/**
 * Build a renderable URL for a local image path stored in the SQLite library.
 * Uses Tauri's asset protocol (configured in tauri.conf.json) so we can
 * stream files from the user's app data folder directly into <img>.
 *
 * Returns `undefined` for empty paths so callers can fall through to a
 * placeholder.
 */
export function assetUrl(path?: string | null): string | undefined {
  if (!path) return undefined;
  const trimmed = path.trim();
  if (!trimmed) return undefined;

  // Already an http(s) or asset URL — pass through. Useful for previews
  // before metadata is committed to disk.
  if (/^(https?:|asset:|data:)/i.test(trimmed)) return trimmed;

  return convertFileSrc(trimmed);
}

import type { Game } from '../types';
import { assetUrl } from './assetUrl';

/**
 * Resolve the image to use as a portrait thumbnail (library tile,
 * sidebar list, details cover floater, etc.).
 *
 * Priority order, falling through whenever a value is missing:
 *   1. The explicit cover (`library_600x900` style box art) — what the
 *      user calls the "core image".
 *   2. The hero/background (in-game key art) — used as a fallback so the
 *      tile is never blank when a Steam title doesn't have a 600x900
 *      portrait uploaded.
 *   3. The first cached screenshot (in-game frame).
 *
 * Returns `undefined` only when the game has no images at all, in which
 * case callers should render the letter placeholder.
 */
export function gameThumbnailUrl(game: Game): string | undefined {
  return (
    assetUrl(game.cover_image_path) ??
    assetUrl(game.hero_image_path) ??
    assetUrl(game.screenshots?.[0])
  );
}

/**
 * True when the game has at least one image (cover, hero or screenshot) the
 * UI can display. The library hides games without one, so entries whose
 * artwork hasn't been fetched yet stay out of the grid until they have it
 * (run the bulk metadata fetch to give them images).
 */
export function hasDisplayableImage(game: Game): boolean {
  return gameThumbnailUrl(game) !== undefined;
}

/**
 * Resolve the image to use as the wide cinematic background
 * (Big Picture hero, details overlay backdrop).
 *
 * Priority order:
 *   1. The first cached in-game screenshot — the user explicitly asked
 *      for in-game pictures behind the library.
 *   2. The hero image (Steam `library_hero.jpg` / IGDB artwork) — still a
 *      fine cinematic image when a screenshot isn't available.
 *   3. The cover, as a final fallback (will be blurred at the call site).
 */
export function gameBackgroundUrl(game: Game): string | undefined {
  return (
    assetUrl(game.screenshots?.[0]) ??
    assetUrl(game.hero_image_path) ??
    assetUrl(game.cover_image_path)
  );
}

import { useEffect, useRef, useState } from 'react';
import { api } from '../api';
import { assetUrl } from '../utils/assetUrl';

const DWELL_MS = 5000;

/**
 * Result of resolving the focused game's trailer.
 *
 * - `url` is a Tauri-asset URL ready for `<video src>`. Null while we
 *   either haven't dwelled long enough, the game has no trailer, or the
 *   user just changed focus.
 * - `ready` flips true the moment we have a URL so the caller can fade
 *   the trailer in over the hero image.
 */
export interface FocusedTrailerState {
  url: string | null;
  ready: boolean;
}

// Process-wide cache of trailer-path probes.  `null` = confirmed
// no-trailer; `string` = on-disk path; `undefined` (no entry) = not
// queried yet.  Keeps focus changes from re-hitting the IPC boundary
// every time the user scrolls back over a known card.
const trailerPathCache = new Map<string, string | null>();

/**
 * Hook: when `gameId` stays focused for ≥ 5 seconds, resolve and
 * return its on-disk trailer (if any) so the caller can render an
 * ambient `<video>` background.  Resets immediately whenever
 * `gameId` changes so the trailer of the *previous* game never
 * leaks into the new focus.
 */
export function useFocusedTrailer(gameId: string | undefined): FocusedTrailerState {
  const [state, setState] = useState<FocusedTrailerState>({ url: null, ready: false });
  const lastQueriedFor = useRef<string | undefined>(undefined);

  useEffect(() => {
    // Reset on every focus change — the previous trailer should never
    // bleed into the new card.
    setState({ url: null, ready: false });
    lastQueriedFor.current = undefined;

    if (!gameId) return;

    let cancelled = false;
    const dwellTimer = window.setTimeout(async () => {
      if (cancelled) return;

      // Cached fast-path: we already know whether this game has a trailer.
      if (trailerPathCache.has(gameId)) {
        const cached = trailerPathCache.get(gameId) ?? null;
        if (cached && !cancelled) {
          setState({ url: assetUrl(cached) ?? null, ready: true });
        }
        return;
      }

      // First-time probe: ask the backend.
      lastQueriedFor.current = gameId;
      try {
        const path = await api.trailers.path(gameId);
        if (cancelled) return;
        trailerPathCache.set(gameId, path);
        if (path) {
          setState({ url: assetUrl(path) ?? null, ready: true });
        }
      } catch {
        // Treat any error as "no trailer for now" but don't pollute
        // the cache — a transient backend issue shouldn't permanently
        // hide a real trailer.
      }
    }, DWELL_MS);

    return () => {
      cancelled = true;
      window.clearTimeout(dwellTimer);
    };
  }, [gameId]);

  return state;
}

/**
 * Forget any cached "no trailer" entries so the next focus dwell
 * re-checks the filesystem. Call after a bulk download finishes so
 * newly-downloaded trailers show up without waiting for the page to
 * remount.
 */
export function clearTrailerPathCache(): void {
  trailerPathCache.clear();
}

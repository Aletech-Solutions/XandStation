import { useEffect, useRef, useState } from 'react';
import { api } from '../api';
import { assetUrl } from '../utils/assetUrl';
import type { GameMetadata, MarketplacePreviewCache } from '../types';

const DWELL_MS = 350;

export interface MarketplacePreview {
  /** Portrait box-art, for tile-sized thumbnails. */
  cover?: string;
  fallbacks: string[];
  /** Wide cinematic art (in-game screenshot / library hero / store
   *  background) suitable as a full-bleed 1920x1080+ backdrop. */
  hero?: string;
  heroFallbacks: string[];
  /** Enriched plain-text description, used only when the vault peer's own
   *  catalog entry has none. */
  description?: string;
  genres: string[];
  developers: string[];
  publishers: string[];
  releaseYear?: number;
  /** Gameplay screenshots, ready to drop straight into <img src>. Local
   *  cached file URLs once persisted, remote provider URLs before that. */
  screenshots: string[];
  loading: boolean;
}

const EMPTY: MarketplacePreview = {
  cover: undefined,
  fallbacks: [],
  hero: undefined,
  heroFallbacks: [],
  description: undefined,
  genres: [],
  developers: [],
  publishers: [],
  releaseYear: undefined,
  screenshots: [],
  loading: false,
};

type Resolved = Omit<MarketplacePreview, 'loading'>;

// Process-wide cache keyed by the vault game id — avoids re-hitting the DB /
// providers every time focus returns to a title already looked up this
// session. The persistent, offline-safe cache lives in SQLite + the image
// cache on disk; this is just a per-session fast path on top of it.
const previewCache = new Map<string, Resolved>();

function fromDbCache(c: MarketplacePreviewCache): Resolved {
  return {
    cover: assetUrl(c.cover_path),
    fallbacks: [],
    hero: assetUrl(c.hero_path),
    heroFallbacks: [],
    description: c.description ?? undefined,
    genres: c.genres ?? [],
    developers: c.developers ?? [],
    publishers: c.publishers ?? [],
    releaseYear: c.release_year ?? undefined,
    screenshots: (c.screenshot_paths ?? [])
      .map((p) => assetUrl(p))
      .filter((u): u is string => Boolean(u)),
  };
}

function fromMetadata(d: GameMetadata): Resolved {
  return {
    cover: d.cover_url,
    fallbacks: d.cover_url_fallbacks ?? [],
    hero: d.hero_url,
    heroFallbacks: d.hero_url_fallbacks ?? [],
    description: d.description,
    genres: d.genres ?? [],
    developers: d.developers ?? [],
    publishers: d.publishers ?? [],
    releaseYear: d.release_year,
    screenshots: d.screenshot_urls ?? [],
  };
}

function dbCacheHasContent(c: MarketplacePreviewCache | null): c is MarketplacePreviewCache {
  return Boolean(
    c &&
      (c.cover_path ||
        c.hero_path ||
        (c.screenshot_paths?.length ?? 0) > 0 ||
        (c.description && c.description.trim())),
  );
}

/**
 * Rich, offline-capable preview (description + gameplay screenshots + high-res
 * cover/hero art) for a marketplace catalog entry that isn't in the local
 * library yet. A vault peer only carries whatever the *archiving* machine
 * happened to have, which is usually missing screenshots and often a low-res
 * cover; this fills the gap using XandStation's own metadata providers (Steam
 * by default, no API key required).
 *
 * Resolution order, cheapest first:
 *   1. In-memory session cache (instant).
 *   2. On-disk SQLite + image cache via `marketplace_preview_get` — instant and
 *      works with no network once populated (the offline guarantee).
 *   3. Live provider lookup (`search` + `previewDetails`); the result is shown
 *      immediately from remote URLs, then persisted with `storePreviewCache`
 *      which downloads the assets locally and returns local paths we swap in.
 *
 * Debounced ~350ms so rapidly moving focus across a row of tiles doesn't fire
 * a request per frame, and race-safe against out-of-order responses.
 */
export function useMarketplacePreview(
  cacheId: string | undefined,
  title: string | undefined,
): MarketplacePreview {
  const [state, setState] = useState<MarketplacePreview>(EMPTY);
  const requestId = useRef(0);

  useEffect(() => {
    if (!cacheId || !title || !title.trim()) {
      setState(EMPTY);
      return;
    }

    const cached = previewCache.get(cacheId);
    if (cached) {
      setState({ ...cached, loading: false });
      return;
    }

    setState({ ...EMPTY, loading: true });
    const myId = ++requestId.current;
    const isStale = () => requestId.current !== myId;

    const dwellTimer = window.setTimeout(async () => {
      // 2. Offline-first: reuse the persisted cache if it has real content.
      try {
        const db = await api.marketplace.getPreviewCache(cacheId);
        if (isStale()) return;
        if (dbCacheHasContent(db)) {
          const resolved = fromDbCache(db);
          previewCache.set(cacheId, resolved);
          setState({ ...resolved, loading: false });
          return;
        }
      } catch {
        if (isStale()) return;
        // DB read failure is non-fatal — fall through to a live lookup.
      }

      // 3. Live provider lookup.
      try {
        const results = await api.metadata.search(title, 'steam');
        if (isStale()) return;
        const best = results[0];
        if (!best) {
          const empty: Resolved = { ...EMPTY };
          previewCache.set(cacheId, empty);
          setState({ ...empty, loading: false });
          return;
        }

        // Show the portrait cover immediately from the cheap search step.
        const partial: Resolved = {
          ...EMPTY,
          cover: best.cover_url,
          fallbacks: best.cover_url_fallbacks ?? [],
        };
        setState({ ...partial, loading: true });

        const details = await api.metadata.previewDetails('steam', best.external_id);
        if (isStale()) return;

        // Render the full remote result right away for responsiveness, then
        // persist in the background so it survives offline next time.
        const remote = fromMetadata(details);
        setState({ ...remote, loading: true });

        try {
          const stored = await api.marketplace.storePreviewCache(cacheId, details);
          if (isStale()) return;
          const resolved = fromDbCache(stored);
          // Prefer local paths where the download succeeded, but keep the
          // remote value as a fallback for any asset that failed to save.
          const merged: Resolved = {
            cover: resolved.cover ?? remote.cover,
            fallbacks: resolved.cover ? [] : remote.fallbacks,
            hero: resolved.hero ?? remote.hero,
            heroFallbacks: resolved.hero ? [] : remote.heroFallbacks,
            description: resolved.description ?? remote.description,
            genres: resolved.genres.length ? resolved.genres : remote.genres,
            developers: resolved.developers.length ? resolved.developers : remote.developers,
            publishers: resolved.publishers.length ? resolved.publishers : remote.publishers,
            releaseYear: resolved.releaseYear ?? remote.releaseYear,
            screenshots: resolved.screenshots.length ? resolved.screenshots : remote.screenshots,
          };
          previewCache.set(cacheId, merged);
          setState({ ...merged, loading: false });
        } catch {
          if (isStale()) return;
          // Persist failed (e.g. disk error) — still show the remote result
          // for this session; don't cache so a later attempt can retry.
          setState({ ...remote, loading: false });
        }
      } catch {
        if (isStale()) return;
        // Offline / provider error and nothing cached — show nothing, and
        // don't cache so retrying later (once back online) can succeed.
        setState({ ...EMPTY, loading: false });
      }
    }, DWELL_MS);

    return () => {
      window.clearTimeout(dwellTimer);
    };
  }, [cacheId, title]);

  return state;
}

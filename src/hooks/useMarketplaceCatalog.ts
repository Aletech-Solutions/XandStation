import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { Game, VaultCatalogEntry, VaultPeer, VaultTransfer } from '../types';
import { api } from '../api';
import { useLibraryStore } from '../store';

export type DownloadState = {
  transfer: VaultTransfer;
  timer: ReturnType<typeof setInterval>;
};

export interface MarketplaceCatalog {
  entries: VaultCatalogEntry[];
  peers: VaultPeer[];
  loading: boolean;
  error: string;
  load: () => void;
  /** Resolves a catalog entry's cover to a loadable URL, or undefined if it
   * has none (an absolute enriched URL, or a peer-relative custom-image
   * path resolved against that peer's base URL). */
  resolveCover: (entry: VaultCatalogEntry) => string | undefined;
  /** Same resolution as `resolveCover`, for the entry's hero/background art. */
  resolveHero: (entry: VaultCatalogEntry) => string | undefined;
  /** Games physically present on this node right now (this node's own
   * catalog row exists *and* its `location` is `"local"`). This is what
   * "Already on this PC" should actually mean — a game this node archived
   * elsewhere still keeps its own catalog row, just with a different
   * `location`, so a plain "does a local row exist" check is wrong. */
  localIds: Set<string>;
  /** Games this node has archived to a peer — it still owns a catalog row,
   * just not with the bytes sitting here anymore. These are restorable
   * (if a matching library entry exists) rather than downloadable. */
  archivedIds: Set<string>;
  /** Peer-held entries, sorted by title. */
  remoteEntries: VaultCatalogEntry[];
  /** Genres for a catalog entry, falling back to the linked library entry.
   * A peer's catalog row is only as rich as whatever the archiving machine
   * happened to have enriched, so for our own archived games the local
   * library copy is often the better source. */
  genresOf: (entry: VaultCatalogEntry) => string[];
  downloads: Record<string, DownloadState>;
  errors: Record<string, string>;
  handleDownload: (entry: VaultCatalogEntry) => Promise<void>;
  /** Games whose pull request was just fired but hasn't returned a real
   * transfer to poll yet — lets the UI show "Starting…" and disable the
   * button on the very first click instead of sitting silently idle until
   * the network round-trip resolves, which is what invited impatient users
   * to click again (and again) and fire off duplicate pulls. */
  pendingDownloads: Set<string>;
  /** Restore progress, keyed by vault game id (same key space as `downloads`). */
  restores: Record<string, DownloadState>;
  restoreErrors: Record<string, string>;
  /** Same as `pendingDownloads`, for restores. */
  pendingRestores: Set<string>;
  /** Brings an archived game (identified by its shared vault game id) back
   * to this PC. Requires a local library entry that's already linked to
   * that vault game (i.e. it was archived from here, not merely visible in
   * the catalog) — `archivedIds` is exactly the set this holds true for. */
  handleRestore: (vaultGameId: string) => Promise<void>;
  /** A completed pull that still needs the user to confirm its launch
   * config (no usable metadata sidecar was found in the folder). */
  configuringGame: Game | null;
  setConfiguringGame: (g: Game | null) => void;
}

/**
 * Shared data layer for the cross-node marketplace catalog: aggregates the
 * local XandVault node's own catalog with every paired peer's, and drives
 * the pull → poll → finalize flow that turns a completed download into a
 * real, launchable library entry. Used by both the desktop
 * `MarketplaceModal` and the Big Picture fullscreen store screen so the two
 * surfaces share one source of truth instead of drifting apart.
 *
 * Polling/loading only runs while `active` is true (the modal/screen is
 * actually open) — all in-flight timers are cleared the moment it isn't.
 */
export function useMarketplaceCatalog(active: boolean): MarketplaceCatalog {
  const libraryGames = useLibraryStore((s) => s.games);
  const [entries, setEntries] = useState<VaultCatalogEntry[]>([]);
  const [peers, setPeers] = useState<VaultPeer[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [downloads, setDownloads] = useState<Record<string, DownloadState>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [restores, setRestores] = useState<Record<string, DownloadState>>({});
  const [restoreErrors, setRestoreErrors] = useState<Record<string, string>>({});
  const [configuringGame, setConfiguringGame] = useState<Game | null>(null);
  // Refs (not state) so the very next click — possibly before React has
  // even re-rendered from this one — sees the in-flight request and bails
  // out immediately, instead of racing the network round-trip.
  const pendingDownloadRef = useRef<Set<string>>(new Set());
  const pendingRestoreRef = useRef<Set<string>>(new Set());
  const [pendingDownloads, setPendingDownloads] = useState<Set<string>>(new Set());
  const [pendingRestores, setPendingRestores] = useState<Set<string>>(new Set());

  // Maps a vault game id back to the local library `Game` that's linked to
  // it, so restoring from the marketplace can call the library's own
  // restore command (which takes a *library* id, not a vault one).
  const vaultIdToLocalGame = useMemo(() => {
    const map = new Map<string, Game>();
    for (const g of libraryGames) {
      if (g.vault_game_id) map.set(g.vault_game_id, g);
    }
    return map;
  }, [libraryGames]);

  const load = useCallback(() => {
    setLoading(true);
    setError('');
    Promise.all([api.vault.catalog(), api.vault.listPeers()])
      .then(([catalog, peerList]) => {
        setEntries(catalog);
        setPeers(peerList);
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)))
      .finally(() => setLoading(false));
  }, []);

  const peerBaseUrls = useMemo(
    () => new Map(peers.map((p) => [p.id, p.base_url.replace(/\/+$/, '')])),
    [peers],
  );

  const resolvePath = useCallback(
    (path: string | null | undefined, peerId: string | null): string | undefined => {
      if (!path) return undefined;
      if (/^https?:\/\//.test(path)) return path;
      if (path.startsWith('/') && peerId) {
        const base = peerBaseUrls.get(peerId);
        if (base) return `${base}${path}`;
      }
      return undefined;
    },
    [peerBaseUrls],
  );

  const resolveCover = useCallback(
    (entry: VaultCatalogEntry) => resolvePath(entry.game.cover_image_path, entry.peer_id),
    [resolvePath],
  );
  const resolveHero = useCallback(
    (entry: VaultCatalogEntry) => resolvePath(entry.game.hero_image_path, entry.peer_id),
    [resolvePath],
  );

  useEffect(() => {
    if (!active) return;
    load();
  }, [active, load]);

  useEffect(() => {
    if (active) return;
    setDownloads((prev) => {
      Object.values(prev).forEach((d) => clearInterval(d.timer));
      return {};
    });
    setRestores((prev) => {
      Object.values(prev).forEach((d) => clearInterval(d.timer));
      return {};
    });
    pendingDownloadRef.current.clear();
    pendingRestoreRef.current.clear();
    setPendingDownloads(new Set());
    setPendingRestores(new Set());
  }, [active]);
  useEffect(
    () => () => {
      setDownloads((prev) => {
        Object.values(prev).forEach((d) => clearInterval(d.timer));
        return prev;
      });
      setRestores((prev) => {
        Object.values(prev).forEach((d) => clearInterval(d.timer));
        return prev;
      });
    },
    [],
  );

  // This node's own catalog rows (peer_id === null) — every game it has
  // *ever* held, whether the bytes are still here (`location: "local"`) or
  // it archived them to a peer (`location: "remote"`, still tracked so it
  // shows up as "yours" instead of a stranger's copy).
  const localEntries = useMemo(
    () => new Map(entries.filter((e) => e.peer_id === null).map((e) => [e.game.id, e])),
    [entries],
  );
  const localIds = useMemo(
    () =>
      new Set(
        Array.from(localEntries.values())
          .filter((e) => e.game.location === 'local')
          .map((e) => e.game.id),
      ),
    [localEntries],
  );
  const archivedIds = useMemo(
    () =>
      new Set(
        Array.from(localEntries.values())
          .filter((e) => e.game.location !== 'local')
          .map((e) => e.game.id),
      ),
    [localEntries],
  );

  const remoteEntries = useMemo(
    () =>
      entries
        .filter((e) => e.peer_id !== null)
        .sort((a, b) => a.game.title.localeCompare(b.game.title)),
    [entries],
  );

  const genresOf = useCallback(
    (entry: VaultCatalogEntry): string[] =>
      entry.game.genres.length > 0
        ? entry.game.genres
        : (vaultIdToLocalGame.get(entry.game.id)?.genres ?? []),
    [vaultIdToLocalGame],
  );

  const handleDownload = useCallback(
    async (entry: VaultCatalogEntry) => {
      if (!entry.peer_id) return;
      const key = entry.game.id;
      // Guards against the double/triple-click a user makes when the first
      // click doesn't *look* like it did anything yet — the ref is set
      // synchronously, before the `await` below ever yields, so a second
      // call for the same game made a moment later sees it and bails out
      // instead of firing a second pull for the same game.
      //
      // An *existing* entry only blocks a retry while it's still in flight; a
      // failed/cancelled one must be retryable ("Retry Download"), so we drop
      // its stale poller and fall through to start a fresh attempt (which
      // resumes from the preserved staging folder on the vault side).
      if (pendingDownloadRef.current.has(key)) return;
      const existingDownload = downloads[key];
      if (existingDownload) {
        if (!['failed', 'cancelled'].includes(existingDownload.transfer.status)) return;
        clearInterval(existingDownload.timer);
      }
      pendingDownloadRef.current.add(key);
      setPendingDownloads(new Set(pendingDownloadRef.current));
      setErrors((prev) => ({ ...prev, [key]: '' }));
      try {
        const transfer = await api.vault.pull(entry.peer_id, entry.game.id);
        const timer = setInterval(async () => {
          try {
            const t = await api.vault.getTransfer(transfer.id);
            setDownloads((prev) => ({ ...prev, [key]: { transfer: t, timer } }));
            if (['completed', 'failed', 'cancelled'].includes(t.status)) {
              clearInterval(timer);
              if (t.status === 'completed') {
                load();
                // The vault node only registers a catalog entry for a pulled
                // game — bridge that into a real, launchable library entry,
                // auto-configuring it from the folder's metadata sidecar
                // when one is present.
                try {
                  const result = await api.vault.finalizePull(t.game_id);
                  if (result.needs_manual_config && result.game) {
                    setConfiguringGame(result.game);
                  }
                } catch (e: unknown) {
                  setErrors((prev) => ({
                    ...prev,
                    [key]: `Downloaded, but couldn't add it to your library automatically: ${
                      e instanceof Error ? e.message : String(e)
                    }`,
                  }));
                }
              }
            }
          } catch {
            clearInterval(timer);
          }
        }, 1500);
        setDownloads((prev) => ({ ...prev, [key]: { transfer, timer } }));
      } catch (e: unknown) {
        setErrors((prev) => ({ ...prev, [key]: e instanceof Error ? e.message : String(e) }));
      } finally {
        pendingDownloadRef.current.delete(key);
        setPendingDownloads(new Set(pendingDownloadRef.current));
      }
    },
    [downloads, load],
  );

  const handleRestore = useCallback(
    async (vaultGameId: string) => {
      // Same synchronous dedup as `handleDownload` — see comment there. A
      // failed/cancelled restore stays retryable ("Retry Restore"): drop its
      // stale poller and fall through to a fresh attempt that resumes from the
      // preserved staging folder on the vault side.
      if (pendingRestoreRef.current.has(vaultGameId)) return;
      const existingRestore = restores[vaultGameId];
      if (existingRestore) {
        if (!['failed', 'cancelled'].includes(existingRestore.transfer.status)) return;
        clearInterval(existingRestore.timer);
      }
      const localGame = vaultIdToLocalGame.get(vaultGameId);
      if (!localGame) {
        setRestoreErrors((prev) => ({
          ...prev,
          [vaultGameId]: "This game isn't linked to a library entry on this PC yet — open it from your Library to restore it.",
        }));
        return;
      }
      pendingRestoreRef.current.add(vaultGameId);
      setPendingRestores(new Set(pendingRestoreRef.current));
      setRestoreErrors((prev) => ({ ...prev, [vaultGameId]: '' }));
      try {
        const transfer = await api.vault.restore(localGame.id);
        const timer = setInterval(async () => {
          try {
            const t = await api.vault.transferStatus(localGame.id);
            if (!t) return;
            setRestores((prev) => ({ ...prev, [vaultGameId]: { transfer: t, timer } }));
            if (['completed', 'failed', 'cancelled'].includes(t.status)) {
              clearInterval(timer);
              if (t.status === 'completed') {
                load();
                try {
                  // The vault node restores files under its own storage
                  // root, almost never the original path — re-point the
                  // library entry's executable/rom/emulator at wherever it
                  // actually landed.
                  await api.vault.finalizeRestore(localGame.id);
                } catch {
                  /* non-fatal — the game is still restored, just needs manual config */
                }
              }
            }
          } catch {
            clearInterval(timer);
          }
        }, 2000);
        setRestores((prev) => ({ ...prev, [vaultGameId]: { transfer, timer } }));
      } catch (e: unknown) {
        setRestoreErrors((prev) => ({ ...prev, [vaultGameId]: e instanceof Error ? e.message : String(e) }));
      } finally {
        pendingRestoreRef.current.delete(vaultGameId);
        setPendingRestores(new Set(pendingRestoreRef.current));
      }
    },
    [vaultIdToLocalGame, load, restores],
  );

  return {
    entries,
    peers,
    loading,
    error,
    load,
    resolveCover,
    resolveHero,
    localIds,
    archivedIds,
    remoteEntries,
    genresOf,
    downloads,
    errors,
    handleDownload,
    pendingDownloads,
    restores,
    restoreErrors,
    handleRestore,
    pendingRestores,
    configuringGame,
    setConfiguringGame,
  };
}

/** One chip in the marketplace's category row. */
export interface CatalogCategory {
  id: string;
  label: string;
  /** How many catalog entries fall under it, shown on the chip. */
  count: number;
  filter: (entry: VaultCatalogEntry) => boolean;
}

/** How many genre chips to surface before the row gets unwieldy. */
const TOP_GENRE_LIMIT = 8;

/**
 * Build the marketplace's category chips from the network catalog, mirroring
 * the Big Picture home's genre tabs (ALL / RACING / RPG …) so browsing a peer
 * feels the same as browsing your own library.
 *
 * Genres are ranked by how many games carry them, so the row reflects what's
 * actually on the network instead of a hardcoded taxonomy. Games whose catalog
 * row has no genre at all would otherwise be reachable only from ALL, so they
 * get their own chip rather than quietly disappearing behind every filter.
 */
export function buildCatalogCategories(
  entries: VaultCatalogEntry[],
  genresOf: (entry: VaultCatalogEntry) => string[],
  archivedIds: Set<string>,
): CatalogCategory[] {
  const normalized = (entry: VaultCatalogEntry) =>
    genresOf(entry)
      .map((g) => g.trim())
      .filter(Boolean);

  const counts = new Map<string, { label: string; count: number }>();
  let uncategorized = 0;
  for (const entry of entries) {
    const genres = normalized(entry);
    if (genres.length === 0) {
      uncategorized += 1;
      continue;
    }
    for (const genre of genres) {
      const key = genre.toLowerCase();
      const hit = counts.get(key);
      if (hit) hit.count += 1;
      else counts.set(key, { label: genre, count: 1 });
    }
  }

  const categories: CatalogCategory[] = [
    { id: 'all', label: 'ALL', count: entries.length, filter: () => true },
  ];

  const archivedCount = entries.filter((e) => archivedIds.has(e.game.id)).length;
  if (archivedCount > 0) {
    categories.push({
      id: 'archived',
      label: 'YOUR ARCHIVE',
      count: archivedCount,
      filter: (e) => archivedIds.has(e.game.id),
    });
  }

  for (const [key, { label, count }] of Array.from(counts.entries())
    .sort((a, b) => b[1].count - a[1].count || a[1].label.localeCompare(b[1].label))
    .slice(0, TOP_GENRE_LIMIT)) {
    categories.push({
      id: `genre:${key}`,
      label: label.toUpperCase(),
      count,
      filter: (e) => normalized(e).some((g) => g.toLowerCase() === key),
    });
  }

  if (uncategorized > 0) {
    categories.push({
      id: 'uncategorized',
      label: 'UNCATEGORIZED',
      count: uncategorized,
      filter: (e) => normalized(e).length === 0,
    });
  }

  return categories;
}

/** Title/genre/developer substring filter shared by every marketplace UI. */
export function filterCatalogEntries(list: VaultCatalogEntry[], query: string): VaultCatalogEntry[] {
  const q = query.trim().toLowerCase();
  if (!q) return list;
  return list.filter(
    (e) =>
      e.game.title.toLowerCase().includes(q) ||
      e.game.genres.some((g) => g.toLowerCase().includes(q)) ||
      e.game.developers.some((d) => d.toLowerCase().includes(q)),
  );
}

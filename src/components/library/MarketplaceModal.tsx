import { useMemo, useState } from 'react';
import {
  Search,
  Download,
  DownloadCloud,
  Check,
  Loader2,
  Server,
  HardDrive,
  RefreshCw,
  AlertCircle,
  PackageSearch,
} from 'lucide-react';
import { Modal } from '../ui/Modal';
import { Button } from '../ui/Button';
import { EditGameModal } from './EditGameModal';
import { formatBytes } from '../../utils/format';
import type { VaultCatalogEntry } from '../../types';
import {
  buildCatalogCategories,
  filterCatalogEntries,
  useMarketplaceCatalog,
  type CatalogCategory,
  type DownloadState,
} from '../../hooks/useMarketplaceCatalog';

/** A titled block of the catalog listing (one genre, or the active filter). */
interface CatalogSection {
  id: string;
  label: string;
  entries: VaultCatalogEntry[];
}

const entryKey = (entry: VaultCatalogEntry) => `${entry.peer_id}:${entry.game.id}`;

interface MarketplaceModalProps {
  open: boolean;
  onClose: () => void;
}

/**
 * Cross-node game browser: aggregates this XandStation's local XandVault
 * node catalog with every paired peer's catalog, letting the user download
 * ("pull") a copy of a game sitting on a remote cold-storage peer without
 * requiring it to give up its own copy. Data layer is shared with the Big
 * Picture fullscreen store screen (`BigPictureMarketplace`) via
 * `useMarketplaceCatalog` — this component renders it as a standard overlay
 * modal, same as Settings/Profile, for the desktop widescreen Library UI.
 */
export function MarketplaceModal({ open: isOpen, onClose }: MarketplaceModalProps) {
  const [search, setSearch] = useState('');
  const [categoryId, setCategoryId] = useState('all');
  const {
    loading,
    error,
    load,
    resolveCover,
    localIds,
    archivedIds,
    remoteEntries: allRemoteEntries,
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
  } = useMarketplaceCatalog(isOpen);

  // Chips are built from the whole network catalog so their counts stay
  // meaningful (and the row stays put) while the search box narrows results.
  const categories = useMemo(
    () => buildCatalogCategories(allRemoteEntries, genresOf, archivedIds),
    [allRemoteEntries, genresOf, archivedIds],
  );
  const activeCategory =
    categories.find((c) => c.id === categoryId) ?? categories[0];

  const remoteEntries = useMemo(
    () =>
      filterCatalogEntries(
        activeCategory ? allRemoteEntries.filter(activeCategory.filter) : allRemoteEntries,
        search,
      ),
    [allRemoteEntries, activeCategory, search],
  );

  // With no category filter active the listing is grouped by genre instead of
  // being one flat wall of covers. Each game is filed once, under the first
  // genre it matches in chip order, so nothing is listed twice — and anything
  // whose genres didn't make the chip row still lands in a trailing "Other"
  // block rather than vanishing from the listing entirely.
  const sections = useMemo<CatalogSection[]>(() => {
    if (!activeCategory) return [];
    if (activeCategory.id !== 'all') {
      return [{ id: activeCategory.id, label: activeCategory.label, entries: remoteEntries }];
    }
    const buckets = categories.filter(
      (c) => c.id.startsWith('genre:') || c.id === 'uncategorized',
    );
    const claimed = new Set<string>();
    const out: CatalogSection[] = [];
    for (const bucket of buckets) {
      const entries = remoteEntries.filter(
        (e) => !claimed.has(entryKey(e)) && bucket.filter(e),
      );
      if (entries.length === 0) continue;
      entries.forEach((e) => claimed.add(entryKey(e)));
      out.push({ id: bucket.id, label: bucket.label, entries });
    }
    const leftovers = remoteEntries.filter((e) => !claimed.has(entryKey(e)));
    if (leftovers.length > 0) {
      out.push({ id: 'other', label: 'OTHER', entries: leftovers });
    }
    return out;
  }, [activeCategory, categories, remoteEntries]);

  return (
    <Modal open={isOpen} onClose={onClose} title="Marketplace" size="xl">
      <div className="flex flex-col gap-4">
        <p className="text-xs text-zinc-400">
          Browse games available across your XandVault network — download a copy from any
          paired cold-storage peer without removing it from where it currently lives.
        </p>

        <div className="flex items-center gap-2">
          <div className="relative flex-1">
            <Search size={14} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-zinc-500" />
            <input
              className="w-full bg-zinc-800/80 border border-zinc-700/60 rounded-lg pl-8 pr-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-1 focus:ring-violet-500/60"
              placeholder="Search the network catalog…"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
          </div>
          <Button variant="ghost" size="sm" onClick={load} disabled={loading}>
            {loading ? <Loader2 size={14} className="animate-spin" /> : <RefreshCw size={14} />}
            Refresh
          </Button>
        </div>

        {categories.length > 1 && (
          <div className="flex flex-wrap items-center gap-1.5">
            {categories.map((cat) => (
              <CategoryChip
                key={cat.id}
                category={cat}
                active={activeCategory?.id === cat.id}
                onClick={() => setCategoryId(cat.id)}
              />
            ))}
          </div>
        )}

        {error && (
          <div className="flex items-center gap-2 text-xs text-red-300 bg-red-900/30 border border-red-700/40 rounded-lg px-3 py-2">
            <AlertCircle size={14} className="shrink-0" />
            {error}
          </div>
        )}

        {!loading && remoteEntries.length === 0 && !error && (
          <div className="flex flex-col items-center justify-center gap-2 text-zinc-500 py-16">
            <PackageSearch size={40} strokeWidth={1} />
            {allRemoteEntries.length === 0 ? (
              <>
                <p className="text-sm">No games found on any paired peer.</p>
                <p className="text-xs text-zinc-600">
                  Pair a cold-storage node from the XandVault dashboard to see its catalog here.
                </p>
              </>
            ) : (
              <>
                <p className="text-sm">
                  Nothing here in {activeCategory?.label.toLowerCase() ?? 'this category'}.
                </p>
                <p className="text-xs text-zinc-600">
                  Pick another category, or clear the search to see the whole network.
                </p>
              </>
            )}
          </div>
        )}

        {sections.map((section) => (
          <section key={section.id} className="flex flex-col gap-2">
            {sections.length > 1 && (
              <h3 className="text-[11px] font-semibold tracking-[0.2em] uppercase text-zinc-400">
                {section.label}
                <span className="ml-2 text-zinc-600">{section.entries.length}</span>
              </h3>
            )}
            <div className="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-4 gap-3">
              {section.entries.map((entry) => (
                <MarketplaceCard
                  key={entryKey(entry)}
                  entry={entry}
                  cover={resolveCover(entry)}
                  alreadyLocal={localIds.has(entry.game.id)}
                  isArchivedHere={archivedIds.has(entry.game.id)}
                  download={downloads[entry.game.id]}
                  restore={restores[entry.game.id]}
                  pendingDownload={pendingDownloads.has(entry.game.id)}
                  pendingRestore={pendingRestores.has(entry.game.id)}
                  downloadError={errors[entry.game.id]}
                  restoreError={restoreErrors[entry.game.id]}
                  onDownload={() => handleDownload(entry)}
                  onRestore={() => handleRestore(entry.game.id)}
                />
              ))}
            </div>
          </section>
        ))}

        {localIds.size > 0 && (
          <p className="flex items-center gap-1.5 text-[11px] text-zinc-500 pt-1 border-t border-zinc-800">
            <HardDrive size={11} />
            {localIds.size} game(s) already stored on this node.
          </p>
        )}
      </div>

      {configuringGame && (
        <EditGameModal
          open
          game={configuringGame}
          onClose={() => setConfiguringGame(null)}
        />
      )}
    </Modal>
  );
}

function CategoryChip({
  category,
  active,
  onClick,
}: {
  category: CatalogCategory;
  active: boolean;
  onClick: () => void;
}) {
  return (
    <button
      onClick={onClick}
      className={[
        'flex items-center gap-1.5 px-3 py-1 rounded-full text-[11px] font-semibold uppercase tracking-wide border transition-colors',
        active
          ? 'bg-violet-500/20 border-violet-500/40 text-violet-200'
          : 'bg-zinc-800/60 border-zinc-700/50 text-zinc-400 hover:text-zinc-200 hover:border-zinc-600',
      ].join(' ')}
    >
      {category.label}
      <span className={active ? 'text-violet-300/70' : 'text-zinc-600'}>{category.count}</span>
    </button>
  );
}

const TERMINAL_STATUSES = ['completed', 'failed', 'cancelled'];

function progressPct(state?: DownloadState): number {
  if (!state || state.transfer.bytes_total <= 0) return 0;
  return Math.min(100, Math.round((state.transfer.bytes_done / state.transfer.bytes_total) * 100));
}

/**
 * One catalog entry in the desktop grid: cover, owning peer, and whichever
 * action actually applies — download a peer's copy, restore your own archived
 * one, or nothing at all when the game is already sitting on this PC.
 */
function MarketplaceCard({
  entry,
  cover,
  alreadyLocal,
  isArchivedHere,
  download,
  restore,
  pendingDownload,
  pendingRestore,
  downloadError,
  restoreError,
  onDownload,
  onRestore,
}: {
  entry: VaultCatalogEntry;
  cover?: string;
  alreadyLocal: boolean;
  isArchivedHere: boolean;
  download?: DownloadState;
  restore?: DownloadState;
  pendingDownload: boolean;
  pendingRestore: boolean;
  downloadError?: string;
  restoreError?: string;
  onDownload: () => void;
  onRestore: () => void;
}) {
  const dlStatus = download?.transfer.status;
  const rsStatus = restore?.transfer.status;
  const isDownloading = pendingDownload || (!!download && !TERMINAL_STATUSES.includes(dlStatus ?? ''));
  const failed = dlStatus === 'failed' || dlStatus === 'cancelled';
  const completed = dlStatus === 'completed';
  const isRestoring = pendingRestore || (!!restore && !TERMINAL_STATUSES.includes(rsStatus ?? ''));
  const restoreFailed = rsStatus === 'failed' || rsStatus === 'cancelled';
  const restored = rsStatus === 'completed';
  const pct = progressPct(download);
  const restorePct = progressPct(restore);

  return (
    <div className="rounded-xl border border-zinc-700/50 bg-zinc-800/40 overflow-hidden flex flex-col">
      <div className="aspect-[3/4] bg-zinc-900 relative">
        {cover ? (
          <img src={cover} alt={entry.game.title} className="w-full h-full object-cover" draggable={false} />
        ) : (
          <div className="w-full h-full flex items-center justify-center bg-gradient-to-br from-zinc-700 to-zinc-900">
            <span className="text-3xl font-bold text-zinc-500">
              {entry.game.title.charAt(0).toUpperCase()}
            </span>
          </div>
        )}
        <div className="absolute top-2 left-2 flex items-center gap-1 bg-black/60 backdrop-blur-sm rounded-full px-2 py-0.5 text-[10px] text-sky-200">
          <Server size={10} /> {entry.peer_name || 'Peer'}
        </div>
      </div>
      <div className="p-3 flex flex-col gap-2 flex-1">
        <p className="text-xs font-medium text-zinc-100 truncate" title={entry.game.title}>
          {entry.game.title}
        </p>
        <p className="text-[10px] text-zinc-500">{formatBytes(entry.game.size_bytes)}</p>

        <div className="mt-auto">
          {alreadyLocal || completed ? (
            <div className="flex items-center gap-1.5 text-[11px] text-emerald-300">
              <Check size={13} /> Already on this PC
            </div>
          ) : isDownloading ? (
            <div className="space-y-1">
              <div className="h-1.5 rounded-full bg-zinc-700 overflow-hidden">
                <div className="h-full bg-sky-500 transition-all" style={{ width: `${pct}%` }} />
              </div>
              <p className="text-[10px] text-zinc-400">
                {!download || dlStatus === 'pending' ? 'Starting…' : `${pct}%`}
              </p>
            </div>
          ) : isArchivedHere && !restored ? (
            isRestoring ? (
              <div className="space-y-1">
                <div className="h-1.5 rounded-full bg-zinc-700 overflow-hidden">
                  <div
                    className="h-full bg-emerald-500 transition-all"
                    style={{ width: `${restorePct}%` }}
                  />
                </div>
                <p className="text-[10px] text-zinc-400">
                  {!restore || rsStatus === 'pending' ? 'Starting…' : `${restorePct}%`}
                </p>
              </div>
            ) : (
              <Button
                size="sm"
                variant={restoreFailed ? 'danger' : 'secondary'}
                className="w-full justify-center text-[11px]"
                onClick={onRestore}
                title="This is your own game, archived to cold storage — bring it back to this PC"
              >
                <DownloadCloud size={12} />
                {restoreFailed ? 'Retry Restore' : 'Restore'}
              </Button>
            )
          ) : (
            <Button
              size="sm"
              variant={failed ? 'danger' : 'secondary'}
              className="w-full justify-center text-[11px]"
              onClick={onDownload}
            >
              <Download size={12} />
              {failed ? 'Retry' : 'Download'}
            </Button>
          )}
          {downloadError && <p className="text-[10px] text-red-400 mt-1">{downloadError}</p>}
          {isArchivedHere && restoreError && (
            <p className="text-[10px] text-red-400 mt-1">{restoreError}</p>
          )}
        </div>
      </div>
    </div>
  );
}

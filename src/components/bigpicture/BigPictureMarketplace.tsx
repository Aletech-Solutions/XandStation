import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { motion } from 'framer-motion';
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
  X,
  Sparkles,
  Cloud,
} from 'lucide-react';
import type { VaultCatalogEntry } from '../../types';
import {
  buildCatalogCategories,
  filterCatalogEntries,
  useMarketplaceCatalog,
  type CatalogCategory,
} from '../../hooks/useMarketplaceCatalog';
import { useMarketplacePreview } from '../../hooks/useMarketplacePreview';
import { useController, useGamepad, type ControllerAction, type ControllerKind } from '../../hooks/useController';
import { Button } from '../ui/Button';
import { EditGameModal } from '../library/EditGameModal';
import { formatBytes } from '../../utils/format';

interface BigPictureMarketplaceProps {
  open: boolean;
  onClose: () => void;
}

/**
 * Fullscreen, controller-navigable Marketplace screen for Big Picture mode —
 * a store-style browser (hero art + info panel + a network row) instead of
 * the desktop's centered grid modal. Shares its data layer with
 * `MarketplaceModal` via `useMarketplaceCatalog`.
 *
 * The focused entry's hero art, description and gameplay screenshots are
 * looked up live against XandStation's own metadata providers
 * (`useMarketplacePreview`, same infra as the desktop enrichment flow) since a
 * peer's catalog only ever carries whatever the *archiving* machine happened
 * to have — often missing screenshots and a low-res cover. The result is
 * downloaded and cached locally so it keeps rendering offline afterward, and
 * falls back to the vault-provided cover/hero when no better match exists, so
 * browsing always shows *something*.
 *
 * Self-contained: owns its own `useController` instance (only active while
 * `open`), so it can be dropped into either Big Picture template in place of
 * the shared `MarketplaceModal` without touching that page's own
 * navigation switchboard — it already swallows all non-`back` actions while
 * the marketplace is open.
 */
export function BigPictureMarketplace({ open, onClose }: BigPictureMarketplaceProps) {
  const [search, setSearch] = useState('');
  const [focusedIdx, setFocusedIdx] = useState(0);
  const [categoryIdx, setCategoryIdx] = useState(0);
  const [heroIdx, setHeroIdx] = useState(0);
  const searchRef = useRef<HTMLInputElement>(null);
  const rowRef = useRef<HTMLDivElement>(null);
  const { kind } = useGamepad();

  const {
    loading,
    error,
    load,
    resolveCover,
    resolveHero,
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
  } = useMarketplaceCatalog(open);

  // Chips are built from the whole network catalog, not the search results, so
  // the row doesn't reshuffle underneath the user while they type.
  const categories = useMemo(
    () => buildCatalogCategories(allRemoteEntries, genresOf, archivedIds),
    [allRemoteEntries, genresOf, archivedIds],
  );
  const activeCategory: CatalogCategory | undefined =
    categories[Math.min(categoryIdx, categories.length - 1)] ?? categories[0];

  const remoteEntries = useMemo(
    () =>
      filterCatalogEntries(
        activeCategory ? allRemoteEntries.filter(activeCategory.filter) : allRemoteEntries,
        search,
      ),
    [allRemoteEntries, activeCategory, search],
  );

  useEffect(() => {
    setFocusedIdx((i) => (remoteEntries.length === 0 ? 0 : Math.min(i, remoteEntries.length - 1)));
  }, [remoteEntries.length]);

  // Fresh browsing state every time the screen opens.
  useEffect(() => {
    if (open) {
      setFocusedIdx(0);
      setCategoryIdx(0);
      setSearch('');
    }
  }, [open]);

  const focused = remoteEntries[focusedIdx] as VaultCatalogEntry | undefined;
  const art = useMarketplacePreview(focused?.game.id, focused?.game.title);

  // Ordered by quality: a real widescreen hero (in-game screenshot / library
  // hero / store background, ~1920x1080+) first, then the same chain the
  // provider itself would fall back through, then whatever the vault peer
  // happens to have stored, and only as an absolute last resort a portrait
  // cover stretched to fill the screen (better than a flat gradient).
  const heroCandidates = useMemo(() => {
    const list: string[] = [];
    const push = (v: string | undefined) => {
      if (v && !list.includes(v)) list.push(v);
    };
    push(art.hero);
    art.heroFallbacks.forEach(push);
    if (focused) push(resolveHero(focused));
    push(art.cover);
    art.fallbacks.forEach(push);
    if (focused) push(resolveCover(focused));
    return list;
  }, [art.hero, art.heroFallbacks, art.cover, art.fallbacks, focused, resolveHero, resolveCover]);

  useEffect(() => setHeroIdx(0), [focused?.game.id, heroCandidates.join('|')]);

  const scrollToCard = useCallback((idx: number) => {
    const row = rowRef.current;
    if (!row) return;
    const card = row.children[idx] as HTMLElement | undefined;
    if (!card) return;
    // Deliberately scroll the row's own scrollLeft directly instead of
    // card.scrollIntoView(): per the CSS Overflow spec, overflow:hidden
    // ancestors are still valid scroll containers for scrollIntoView, and
    // this app sets `overflow: hidden` on html/body/#root — so `inline:
    // 'center'` was walking all the way up and nudging the *page's* scroll
    // offset too, clipping the hero title/description off the left edge of
    // the screen instead of just centering the card within this row.
    const target = card.offsetLeft - (row.clientWidth - card.clientWidth) / 2;
    row.scrollTo({ left: Math.max(0, target), behavior: 'smooth' });
  }, []);

  // Switching category re-slices the row, so start from its first tile
  // instead of leaving focus stranded mid-scroll on an unrelated game.
  const selectCategory = useCallback((idx: number) => {
    setCategoryIdx(idx);
    setFocusedIdx(0);
    rowRef.current?.scrollTo({ left: 0, behavior: 'smooth' });
  }, []);

  const cycleCategory = useCallback(
    (delta: number) => {
      if (categories.length <= 1) return;
      setCategoryIdx((i) => (i + delta + categories.length) % categories.length);
      setFocusedIdx(0);
      rowRef.current?.scrollTo({ left: 0, behavior: 'smooth' });
    },
    [categories.length],
  );

  const handleAction = useCallback(
    (action: ControllerAction) => {
      // Typing in the search box swallows everything except an explicit
      // back/escape to drop focus back to grid navigation.
      if (document.activeElement === searchRef.current) {
        if (action === 'back') searchRef.current?.blur();
        return;
      }
      switch (action) {
        case 'left':
          setFocusedIdx((i) => {
            const next = Math.max(0, i - 1);
            if (next !== i) scrollToCard(next);
            return next;
          });
          break;
        case 'right':
          setFocusedIdx((i) => {
            const next = Math.min(remoteEntries.length - 1, i + 1);
            if (next !== i) scrollToCard(next);
            return next;
          });
          break;
        case 'confirm':
        case 'details':
          if (focused) {
            if (archivedIds.has(focused.game.id)) void handleRestore(focused.game.id);
            else void handleDownload(focused);
          }
          break;
        case 'prevTab':
          cycleCategory(-1);
          break;
        case 'nextTab':
          cycleCategory(1);
          break;
        case 'back':
          onClose();
          break;
        case 'topMenu':
        case 'start':
          searchRef.current?.focus();
          break;
      }
    },
    [
      archivedIds,
      cycleCategory,
      focused,
      handleDownload,
      handleRestore,
      onClose,
      remoteEntries.length,
      scrollToCard,
    ],
  );

  useController({ onAction: handleAction, enabled: open });

  if (!open) return null;

  const heroSrc = heroCandidates[heroIdx];
  const isHeroHighRes = heroIdx === 0 && !!art.hero;
  const dl = focused ? downloads[focused.game.id] : undefined;
  const isPendingDownload = focused ? pendingDownloads.has(focused.game.id) : false;
  const isDownloading =
    isPendingDownload || (!!dl && !['completed', 'failed', 'cancelled'].includes(dl.transfer.status));
  const failed = dl?.transfer.status === 'failed' || dl?.transfer.status === 'cancelled';
  const alreadyLocal = focused ? localIds.has(focused.game.id) : false;
  const isArchivedHere = focused ? archivedIds.has(focused.game.id) : false;
  const completed = dl?.transfer.status === 'completed';
  const pct =
    dl && dl.transfer.bytes_total > 0
      ? Math.min(100, Math.round((dl.transfer.bytes_done / dl.transfer.bytes_total) * 100))
      : 0;
  const rs = focused ? restores[focused.game.id] : undefined;
  const isPendingRestore = focused ? pendingRestores.has(focused.game.id) : false;
  const isRestoring =
    isPendingRestore || (!!rs && !['completed', 'failed', 'cancelled'].includes(rs.transfer.status));
  const restoreFailed = rs?.transfer.status === 'failed' || rs?.transfer.status === 'cancelled';
  const restored = rs?.transfer.status === 'completed';
  const restorePct =
    rs && rs.transfer.bytes_total > 0
      ? Math.min(100, Math.round((rs.transfer.bytes_done / rs.transfer.bytes_total) * 100))
      : 0;
  const localCount = localIds.size;

  // Prefer the vault peer's own catalog text/metadata; fall back to what the
  // live/offline-cached enrichment resolved when the peer entry is sparse.
  const developers =
    focused && focused.game.developers.length ? focused.game.developers : art.developers;
  const publishers =
    focused && focused.game.publishers.length ? focused.game.publishers : art.publishers;
  const genres = focused && focused.game.genres.length ? focused.game.genres : art.genres;
  const description = focused ? focused.game.description || art.description : undefined;

  return (
    <div className="fixed inset-0 z-[70] bg-black overflow-hidden select-none flex flex-col">
      {/* ---------- Backdrop ---------- */}
      <div className="absolute inset-0">
        {heroSrc ? (
          <img
            key={heroSrc}
            src={heroSrc}
            alt=""
            aria-hidden
            className={`absolute inset-0 w-full h-full object-cover ${isHeroHighRes ? '' : 'blur-[2px] scale-105'}`}
            draggable={false}
            onError={() => setHeroIdx((i) => i + 1)}
          />
        ) : (
          <div className="absolute inset-0 bg-gradient-to-br from-sky-950 via-zinc-950 to-black" />
        )}
        <div className="absolute inset-0 bg-black/40" />
        <div className="absolute inset-0 bg-gradient-to-t from-black via-black/60 to-black/10" />
        <div className="absolute inset-0 bg-gradient-to-r from-black/85 via-black/25 to-transparent" />
      </div>

      {/* ---------- Top bar ---------- */}
      <div className="relative z-10 flex items-center justify-between px-12 pt-8 shrink-0">
        <div>
          <h1 className="text-sm font-bold tracking-[0.35em] text-sky-300 uppercase">Marketplace</h1>
          <p className="text-[11px] text-zinc-400 mt-1">
            {loading
              ? 'Scanning your XandVault network…'
              : remoteEntries.length === allRemoteEntries.length
                ? `${remoteEntries.length} game(s) available across paired peers`
                : `${remoteEntries.length} of ${allRemoteEntries.length} game(s) shown`}
          </p>
        </div>
        <div className="flex items-center gap-3">
          <div className="relative">
            <Search size={13} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-zinc-500" />
            <input
              ref={searchRef}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search the network…"
              className="w-56 bg-black/40 border border-white/10 rounded-full pl-7 pr-3 py-1.5 text-xs text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-1 focus:ring-sky-500/60"
            />
          </div>
          <button
            onClick={load}
            disabled={loading}
            className="w-8 h-8 rounded-full bg-black/40 hover:bg-black/60 border border-white/10 flex items-center justify-center text-zinc-300"
          >
            {loading ? <Loader2 size={14} className="animate-spin" /> : <RefreshCw size={14} />}
          </button>
          <button
            onClick={onClose}
            className="flex items-center gap-2 bg-black/40 hover:bg-black/60 border border-white/10 text-zinc-200 px-4 py-2 rounded-full text-xs"
          >
            <X size={13} /> Close
          </button>
        </div>
      </div>

      {/* ---------- Category chips ---------- */}
      {categories.length > 1 && (
        <div className="relative z-10 px-12 pt-5 shrink-0">
          <CategoryChips
            categories={categories}
            activeIndex={Math.min(categoryIdx, categories.length - 1)}
            onSelect={selectCategory}
            kind={kind}
          />
        </div>
      )}

      {/* ---------- Main content ---------- */}
      <div className="relative z-10 flex-1 flex flex-col justify-end min-h-0">
        {error && (
          <div className="mx-12 mb-4 flex items-center gap-2 text-xs text-red-300 bg-red-900/40 border border-red-700/40 rounded-lg px-3 py-2 w-fit">
            <AlertCircle size={14} /> {error}
          </div>
        )}

        {!loading && remoteEntries.length === 0 && !error ? (
          <div className="flex-1 flex flex-col items-center justify-center gap-3 text-zinc-500">
            <PackageSearch size={56} strokeWidth={1} />
            {allRemoteEntries.length === 0 ? (
              <>
                <p className="text-base">No games found on any paired peer.</p>
                <p className="text-xs text-zinc-600">
                  Pair a cold-storage node from the XandVault dashboard to see its catalog here.
                </p>
              </>
            ) : (
              <>
                <p className="text-base">
                  Nothing here in {activeCategory?.label.toLowerCase() ?? 'this category'}.
                </p>
                <p className="text-xs text-zinc-600">
                  Pick another category, or clear the search to see the whole network.
                </p>
              </>
            )}
          </div>
        ) : focused ? (
          <div className="px-12 pb-8 max-w-3xl">
            <div className="flex items-center gap-2 text-[11px] text-sky-200 mb-3">
              {isArchivedHere ? (
                <span className="flex items-center gap-1 text-amber-200">
                  <Cloud size={12} /> Your game, archived on {focused.peer_name || 'a peer'}
                </span>
              ) : (
                <>
                  <Server size={12} /> {focused.peer_name || 'Peer'}
                </>
              )}
              {(art.hero || art.cover) && (
                <span
                  className="flex items-center gap-1 text-emerald-300/90 ml-2"
                  title={
                    art.hero
                      ? "Box art + widescreen background matched via XandStation's own metadata search"
                      : "Box art matched via XandStation's own metadata search"
                  }
                >
                  <Sparkles size={11} /> Enriched
                </span>
              )}
            </div>
            <h2 className="text-5xl font-bold text-white leading-tight mb-3 drop-shadow-lg">
              {focused.game.title}
            </h2>
            <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-zinc-300 mb-4">
              <span>{formatBytes(focused.game.size_bytes)}</span>
              {(focused.game.release_year || art.releaseYear) && (
                <span>{focused.game.release_year || art.releaseYear}</span>
              )}
              {developers.length > 0 && <span>{developers.join(', ')}</span>}
              {publishers.length > 0 && developers.join(', ') !== publishers.join(', ') && (
                <span className="text-zinc-400">{publishers.join(', ')}</span>
              )}
            </div>
            {genres.length > 0 && (
              <div className="flex flex-wrap gap-2 mb-4">
                {genres.slice(0, 5).map((g) => (
                  <span
                    key={g}
                    className="text-[10px] px-2.5 py-1 rounded-full bg-white/10 border border-white/10 text-zinc-200"
                  >
                    {g}
                  </span>
                ))}
              </div>
            )}
            {description && (
              <p className="text-sm text-zinc-300 leading-relaxed line-clamp-3 mb-4 max-w-2xl">
                {description}
              </p>
            )}
            {art.screenshots.length > 0 && (
              <div className="flex gap-2 mb-5 overflow-hidden" aria-label="Gameplay screenshots">
                {art.screenshots.slice(0, 4).map((src, i) => (
                  <img
                    key={src}
                    src={src}
                    alt={`${focused.game.title} gameplay ${i + 1}`}
                    className="h-20 w-36 shrink-0 rounded-md object-cover border border-white/10 shadow-md"
                    draggable={false}
                  />
                ))}
              </div>
            )}

            <div className="flex items-center gap-3">
              {alreadyLocal || completed ? (
                <div className="flex items-center gap-2 text-emerald-300 text-sm font-medium">
                  <Check size={16} /> Already on this PC
                </div>
              ) : isDownloading ? (
                <div className="w-72">
                  <div className="h-2 rounded-full bg-white/10 overflow-hidden">
                    <div className="h-full bg-sky-500 transition-all" style={{ width: `${pct}%` }} />
                  </div>
                  <p className="text-[11px] text-zinc-400 mt-1">
                    {!dl || dl.transfer.status === 'pending' ? 'Starting…' : `${pct}%`}
                  </p>
                </div>
              ) : isArchivedHere && !restored ? (
                isRestoring ? (
                  <div className="w-72">
                    <div className="h-2 rounded-full bg-white/10 overflow-hidden">
                      <div className="h-full bg-emerald-500 transition-all" style={{ width: `${restorePct}%` }} />
                    </div>
                    <p className="text-[11px] text-zinc-400 mt-1">
                      {!rs || rs.transfer.status === 'pending' ? 'Starting…' : `${restorePct}%`}
                    </p>
                  </div>
                ) : (
                  <Button variant={restoreFailed ? 'danger' : 'primary'} onClick={() => handleRestore(focused.game.id)}>
                    <DownloadCloud size={16} /> {restoreFailed ? 'Retry Restore' : 'Restore'}
                  </Button>
                )
              ) : (
                <Button variant={failed ? 'danger' : 'primary'} onClick={() => handleDownload(focused)}>
                  <Download size={16} /> {failed ? 'Retry Download' : 'Download'}
                </Button>
              )}
              {errors[focused.game.id] && (
                <p className="text-xs text-red-400 max-w-xs">{errors[focused.game.id]}</p>
              )}
              {isArchivedHere && restoreErrors[focused.game.id] && (
                <p className="text-xs text-red-400 max-w-xs">{restoreErrors[focused.game.id]}</p>
              )}
            </div>
          </div>
        ) : null}

        {/* ---------- Network row ---------- */}
        {remoteEntries.length > 0 && (
          <div className="px-12 pb-10 shrink-0">
            <h3 className="text-[11px] font-semibold text-zinc-400 tracking-[0.3em] uppercase mb-3">
              {activeCategory && activeCategory.id !== 'all'
                ? `${activeCategory.label} — ${remoteEntries.length} game(s)`
                : 'Available on the Network'}
            </h3>
            <div ref={rowRef} className="flex gap-3 overflow-x-auto pb-2" style={{ scrollbarWidth: 'none' }}>
              {remoteEntries.map((entry, idx) => (
                <MarketTile
                  key={`${entry.peer_id}:${entry.game.id}`}
                  entry={entry}
                  cover={resolveCover(entry)}
                  focused={idx === focusedIdx}
                  owned={
                    localIds.has(entry.game.id) ||
                    downloads[entry.game.id]?.transfer.status === 'completed' ||
                    restores[entry.game.id]?.transfer.status === 'completed'
                  }
                  archived={archivedIds.has(entry.game.id) && restores[entry.game.id]?.transfer.status !== 'completed'}
                  onClick={() => setFocusedIdx(idx)}
                />
              ))}
            </div>
          </div>
        )}
      </div>

      {localCount > 0 && (
        <p className="absolute bottom-4 left-12 z-10 flex items-center gap-1.5 text-[10px] text-zinc-500">
          <HardDrive size={10} /> {localCount} game(s) already stored on this node.
        </p>
      )}

      <div className="absolute bottom-4 right-12 z-10 flex items-center gap-4">
        <Hint kind={kind} label="Browse" text="←/→" />
        {categories.length > 1 && (
          <Hint kind={kind} label="Category" text={shoulderGlyphs(kind).join('/')} />
        )}
        {!(alreadyLocal || completed) && (
          <Hint
            kind={kind}
            label={isArchivedHere ? 'Restore' : 'Download'}
            text={kind === 'keyboard' ? 'Enter' : kind === 'xbox' ? 'A' : '✕'}
          />
        )}
        <Hint kind={kind} label="Back" text={kind === 'keyboard' ? 'Esc' : kind === 'xbox' ? 'B' : '◯'} />
      </div>

      {configuringGame && (
        <EditGameModal open game={configuringGame} onClose={() => setConfiguringGame(null)} />
      )}
    </div>
  );
}

/** Labels for the shoulder buttons that page through categories. */
function shoulderGlyphs(kind: ControllerKind): [string, string] {
  if (kind === 'keyboard') return ['⇧Tab', 'Tab'];
  if (kind === 'xbox') return ['LB', 'RB'];
  return ['L1', 'R1'];
}

/**
 * Genre chip row for the network catalog — the marketplace counterpart to the
 * Big Picture home's category tabs, so the same L1/R1 muscle memory pages
 * through RACING / RPG / … here too.
 */
function CategoryChips({
  categories,
  activeIndex,
  onSelect,
  kind,
}: {
  categories: CatalogCategory[];
  activeIndex: number;
  onSelect: (idx: number) => void;
  kind: ControllerKind;
}) {
  const [left, right] = shoulderGlyphs(kind);
  return (
    <div className="flex items-center gap-3">
      <ShoulderGlyph text={left} />
      <div className="flex items-center gap-1 overflow-x-auto" style={{ scrollbarWidth: 'none' }}>
        {categories.map((cat, idx) => {
          const active = idx === activeIndex;
          return (
            <button
              key={cat.id}
              onClick={() => onSelect(idx)}
              className={[
                'shrink-0 flex items-center gap-1.5 px-4 py-1.5 rounded-full text-[11px] font-bold tracking-wider uppercase transition-colors',
                active ? 'bg-white text-black' : 'text-zinc-300 hover:text-white hover:bg-white/10',
              ].join(' ')}
            >
              <span>{cat.label}</span>
              <span className={active ? 'text-black/50' : 'text-zinc-500'}>{cat.count}</span>
            </button>
          );
        })}
      </div>
      <ShoulderGlyph text={right} />
    </div>
  );
}

function ShoulderGlyph({ text }: { text: string }) {
  return (
    <span className="shrink-0 px-2 h-6 rounded-md bg-black/50 border border-white/10 flex items-center justify-center text-[10px] font-semibold text-zinc-300">
      {text}
    </span>
  );
}

const tileSpring = { type: 'spring' as const, stiffness: 350, damping: 28 };

function MarketTile({
  entry,
  cover,
  focused,
  owned,
  archived,
  onClick,
}: {
  entry: VaultCatalogEntry;
  cover?: string;
  focused: boolean;
  owned: boolean;
  /** This node's own game, currently archived elsewhere — restorable. */
  archived: boolean;
  onClick: () => void;
}) {
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [cover]);

  return (
    <motion.div
      onClick={onClick}
      layout
      animate={{ scale: focused ? 1.08 : 1, y: focused ? -10 : 0, opacity: focused ? 1 : 0.65 }}
      transition={tileSpring}
      className={[
        'relative shrink-0 w-40 aspect-[3/4] rounded-lg overflow-hidden cursor-pointer select-none bg-zinc-800/80',
        focused ? 'shadow-[0_14px_40px_rgba(0,0,0,0.6)] ring-2 ring-white z-10' : 'ring-1 ring-white/10',
      ].join(' ')}
    >
      {cover && !failed ? (
        <img
          src={cover}
          alt={entry.game.title}
          className="w-full h-full object-cover"
          draggable={false}
          onError={() => setFailed(true)}
        />
      ) : (
        <div className="w-full h-full flex items-center justify-center bg-gradient-to-br from-zinc-700 to-zinc-900">
          <span className="text-2xl font-bold text-zinc-500">{entry.game.title.charAt(0).toUpperCase()}</span>
        </div>
      )}
      {!focused && <div className="absolute inset-0 bg-gradient-to-t from-black/60 via-transparent to-transparent" />}
      {owned && (
        <div className="absolute top-1.5 right-1.5 bg-emerald-500/90 rounded-full p-1" title="Already on this PC">
          <Check size={10} className="text-white" />
        </div>
      )}
      {!owned && archived && (
        <div className="absolute top-1.5 right-1.5 bg-amber-500/90 rounded-full p-1" title="Your game, archived — restorable">
          <Cloud size={10} className="text-white" />
        </div>
      )}
      <div className="absolute bottom-0 inset-x-0 p-2 bg-gradient-to-t from-black/85 to-transparent">
        <p className="text-[11px] font-medium text-white truncate">{entry.game.title}</p>
      </div>
    </motion.div>
  );
}

function Hint({ kind, label, text }: { kind: ControllerKind; label: string; text: string }) {
  return (
    <div className="flex items-center gap-1.5 text-[11px] text-zinc-300 font-medium tracking-wide" title={kind}>
      <span className="min-w-[1.5rem] px-1.5 h-6 rounded-md bg-black/50 border border-white/10 flex items-center justify-center font-semibold text-zinc-100">
        {text}
      </span>
      <span className="uppercase text-zinc-400">{label}</span>
    </div>
  );
}

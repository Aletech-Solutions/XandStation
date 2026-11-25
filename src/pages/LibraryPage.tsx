import { useEffect, useMemo, useState } from 'react';
import { loadTheme } from '../hooks/useTheme';
import { DEFAULT_THEME } from '../api';
import type { ThemeConfig } from '../types';
import {
  Plus,
  Search,
  SortAsc,
  SortDesc,
  Monitor,
  Star,
  Gamepad2,
  FolderSearch,
  Settings as SettingsIcon,
  Play,
  Heart,
  Clock,
  Calendar,
  ChevronRight,
  Database,
  Trash2,
  Settings,
  AlertCircle,
  X,
  Store,
} from 'lucide-react';
import { useLibraryStore } from '../store';
import { AddGameModal } from '../components/library/AddGameModal';
import { EditGameModal } from '../components/library/EditGameModal';
import { ScriptsModal } from '../components/library/ScriptsModal';
import { MetadataSearchModal } from '../components/library/MetadataSearchModal';
import { SettingsModal } from '../components/library/SettingsModal';
import { EmulatorsModal } from '../components/library/EmulatorsModal';
import { ScanFolderModal } from '../components/library/ScanFolderModal';
import { MarketplaceModal } from '../components/library/MarketplaceModal';
import { GameContextMenu } from '../components/library/GameContextMenu';
import { Button } from '../components/ui/Button';
import { Spinner } from '../components/ui/Spinner';
import { RichDescription } from '../components/library/RichDescription';
import { assetUrl } from '../utils/assetUrl';
import { gameBackgroundUrl, gameThumbnailUrl } from '../utils/gameImages';
import { formatPlayTime, formatLastPlayed } from '../hooks/usePlayTime';
import type { SortField, Game } from '../types';
import { PlayWithBar } from '../components/controller/InputDevice';

const SORT_OPTIONS: { value: SortField; label: string }[] = [
  { value: 'title', label: 'Title' },
  { value: 'last_played_at', label: 'Last Played' },
  { value: 'play_time_seconds', label: 'Play Time' },
  { value: 'created_at', label: 'Date Added' },
];

export function LibraryPage() {
  const {
    loadGames,
    selectGame,
    selectedGameId,
    searchQuery,
    setSearchQuery,
    sortField,
    sortAsc,
    setSortField,
    toggleSortDirection,
    setAppMode,
    launchGame,
    isLaunching,
    launchError,
    clearLaunchError,
    toggleFavorite,
    deleteGame,
    filteredGames,
    selectedGame,
  } = useLibraryStore();

  const [showAdd, setShowAdd] = useState(false);
  const [showEdit, setShowEdit] = useState(false);
  const [showScripts, setShowScripts] = useState(false);
  const [showMetadata, setShowMetadata] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [showEmulators, setShowEmulators] = useState(false);
  const [showScan, setShowScan] = useState(false);
  const [showMarketplace, setShowMarketplace] = useState(false);
  const [filterFavorites, setFilterFavorites] = useState(false);
  const [filterController, setFilterController] = useState<'all' | 'yes' | 'no' | 'unknown'>('all');
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [theme, setTheme] = useState<ThemeConfig>({ ...DEFAULT_THEME });
  const [contextMenu, setContextMenu] = useState<{ x: number; y: number; game: Game } | null>(null);

  useEffect(() => {
    loadGames();
  }, [loadGames]);

  useEffect(() => {
    loadTheme().then(setTheme).catch(console.error);
  }, []);

  const games = filteredGames().filter((g) => {
    if (filterFavorites && !g.is_favorite) return false;
    if (filterController === 'yes' && g.controller_friendly !== true) return false;
    if (filterController === 'no' && g.controller_friendly !== false) return false;
    if (filterController === 'unknown' && g.controller_friendly != null) return false;
    return true;
  });
  const selected = selectedGame();

  // Auto-select the first game when nothing is selected.
  useEffect(() => {
    if (!selectedGameId && games.length > 0) {
      selectGame(games[0].id);
    }
  }, [selectedGameId, games, selectGame]);

  // Reset delete confirmation when switching games.
  useEffect(() => {
    setConfirmDelete(false);
  }, [selectedGameId]);

  return (
    <div className="flex h-screen overflow-hidden" style={{ background: 'var(--bg-primary)', color: 'var(--text-primary)' }}>
      {/* ================================================================
          LEFT SIDEBAR — Game list (Steam-style)
          ================================================================ */}
      <aside
        className="shrink-0 border-r flex flex-col"
        style={{
          width: 'var(--sidebar-width)',
          background: 'var(--bg-sidebar)',
          borderColor: 'var(--border-color)',
        }}
      >
        {/* Brand + utility row */}
        <div className="px-4 pt-4 pb-2 flex items-center justify-between">
          <div>
            <h1
              className="font-bold tracking-tight"
              style={{
                fontSize: 'var(--title-font-size)',
                color: `hsl(var(--accent-h) var(--accent-s) 65%)`,
              }}
            >
              {theme.appTitle}
            </h1>
            {theme.appSubtitle && (
              <p className="text-[10px] mt-0.5" style={{ color: 'var(--text-muted)' }}>
                {theme.appSubtitle}
              </p>
            )}
          </div>
          <div className="flex items-center gap-1">
            <button
              onClick={() => setShowSettings(true)}
              className="p-1.5 rounded-lg text-zinc-500 hover:text-zinc-200 hover:bg-zinc-700/50 transition-colors"
              title="Settings"
            >
              <SettingsIcon size={15} />
            </button>
            <button
              onClick={() => setAppMode('bigpicture')}
              className="p-1.5 rounded-lg text-zinc-500 hover:text-zinc-200 hover:bg-zinc-700/50 transition-colors"
              title="Big Picture Mode"
            >
              <Monitor size={15} />
            </button>
          </div>
        </div>

        {/* Search */}
        <div className="px-3 pb-2">
          <div className="relative">
            <Search size={14} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-zinc-500" />
            <input
              className="w-full bg-zinc-800/80 border border-zinc-700/60 rounded-lg pl-8 pr-3 py-1.5 text-xs text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-1 focus:ring-violet-500/60"
              placeholder="Search games…"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
            />
          </div>
        </div>

        {/* Filter + sort row */}
        <div className="flex items-center gap-1 px-3 pb-2">
          <button
            onClick={() => setFilterFavorites(false)}
            className="flex-1 flex items-center justify-center gap-1.5 py-1.5 rounded-lg text-[11px] font-medium transition-colors border"
            style={!filterFavorites ? {
              background: `hsl(var(--accent-h) var(--accent-s) 35% / 0.2)`,
              color: `hsl(var(--accent-h) var(--accent-s) 75%)`,
              borderColor: `hsl(var(--accent-h) var(--accent-s) 45% / 0.3)`,
            } : { color: 'var(--text-muted)', borderColor: 'transparent' }}
          >
            All
          </button>
          <button
            onClick={() => setFilterFavorites(true)}
            className="flex-1 flex items-center justify-center gap-1.5 py-1.5 rounded-lg text-[11px] font-medium transition-colors border"
            style={filterFavorites ? {
              background: `hsl(var(--accent-h) var(--accent-s) 35% / 0.2)`,
              color: `hsl(var(--accent-h) var(--accent-s) 75%)`,
              borderColor: `hsl(var(--accent-h) var(--accent-s) 45% / 0.3)`,
            } : { color: 'var(--text-muted)', borderColor: 'transparent' }}
          >
            <Star size={11} /> Favorites
          </button>
          <div className="flex items-center ml-1">
            <select
              className="bg-zinc-800/80 border border-zinc-700/60 rounded-lg px-1.5 py-1.5 text-[11px] text-zinc-400 focus:outline-none cursor-pointer"
              value={filterController}
              onChange={(e) => setFilterController(e.target.value as typeof filterController)}
              title="Filter by controller-friendly flag"
            >
              <option value="all">All input</option>
              <option value="yes">Controller ✓</option>
              <option value="no">Not friendly</option>
              <option value="unknown">Unflagged</option>
            </select>
            <select
              className="bg-zinc-800/80 border border-zinc-700/60 rounded-lg px-1.5 py-1.5 text-[11px] text-zinc-400 focus:outline-none cursor-pointer ml-1"
              value={sortField}
              onChange={(e) => setSortField(e.target.value as SortField)}
            >
              {SORT_OPTIONS.map((o) => (
                <option key={o.value} value={o.value}>{o.label}</option>
              ))}
            </select>
            <button
              onClick={toggleSortDirection}
              className="p-1 text-zinc-500 hover:text-zinc-300 transition-colors"
              title={sortAsc ? 'Ascending' : 'Descending'}
            >
              {sortAsc ? <SortAsc size={13} /> : <SortDesc size={13} />}
            </button>
          </div>
        </div>

        {/* Scrollable game list */}
        <div className="flex-1 overflow-y-auto px-2">
          {games.length === 0 ? (
            <div className="flex flex-col items-center justify-center h-full gap-2 text-zinc-600 px-4">
              <Database size={32} strokeWidth={1} />
              <p className="text-xs text-center">
                {searchQuery ? 'No games match your search' : 'No games in library'}
              </p>
            </div>
          ) : (
            <div className="space-y-0.5 py-1">
              {games.map((game) => (
                <SidebarGameEntry
                  key={game.id}
                  game={game}
                  selected={selectedGameId === game.id}
                  onSelect={() => selectGame(game.id)}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    selectGame(game.id);
                    setContextMenu({ x: e.clientX, y: e.clientY, game });
                  }}
                />
              ))}
            </div>
          )}
        </div>

        {/* Bottom actions */}
        <div className="px-2 py-2 border-t space-y-0.5" style={{ borderColor: 'var(--border-color)' }}>
          <button
            onClick={() => setShowAdd(true)}
            className="w-full flex items-center gap-2 px-3 py-2 rounded-lg text-xs transition-colors font-medium"
            style={{ color: `hsl(var(--accent-h) var(--accent-s) 75%)` }}
          >
            <Plus size={14} />
            Add Game
          </button>
          <button
            onClick={() => setShowEmulators(true)}
            className="w-full flex items-center gap-2 px-3 py-1.5 rounded-lg text-xs text-zinc-400 hover:bg-zinc-800/60 hover:text-zinc-200 transition-colors"
          >
            <Gamepad2 size={14} />
            Emulators
          </button>
          <button
            onClick={() => setShowScan(true)}
            className="w-full flex items-center gap-2 px-3 py-1.5 rounded-lg text-xs text-zinc-400 hover:bg-zinc-800/60 hover:text-zinc-200 transition-colors"
          >
            <FolderSearch size={14} />
            Scan Folder
          </button>
          <button
            onClick={() => setShowMarketplace(true)}
            className="w-full flex items-center gap-2 px-3 py-1.5 rounded-lg text-xs text-zinc-400 hover:bg-zinc-800/60 hover:text-zinc-200 transition-colors"
          >
            <Store size={14} />
            Marketplace
          </button>
        </div>
      </aside>

      {/* ================================================================
          MAIN CONTENT — Hero detail view
          ================================================================ */}
      <main className="flex-1 flex flex-col min-w-0 relative">
        {selected ? (
          <SelectedGameView
            game={selected}
            isLaunching={isLaunching}
            launchError={launchError}
            onClearError={clearLaunchError}
            onLaunch={() => launchGame(selected.id)}
            onToggleFavorite={() => toggleFavorite(selected.id)}
            onEdit={() => setShowEdit(true)}
            onScripts={() => setShowScripts(true)}
            onIdentify={() => setShowMetadata(true)}
            onDelete={() => deleteGame(selected.id)}
            confirmDelete={confirmDelete}
            setConfirmDelete={setConfirmDelete}
          />
        ) : (
          <div className="flex-1 flex flex-col items-center justify-center gap-4 text-zinc-600">
            <Database size={56} strokeWidth={1} />
            <p className="text-lg font-medium">Select a game</p>
            <p className="text-sm">Choose a game from the sidebar, or add one to get started.</p>
            <Button variant="primary" size="sm" onClick={() => setShowAdd(true)}>
              <Plus size={14} /> Add Game
            </Button>
          </div>
        )}
      </main>

      {/* Modals */}
      <AddGameModal open={showAdd} onClose={() => setShowAdd(false)} />
      <SettingsModal open={showSettings} onClose={() => setShowSettings(false)} />
      <EmulatorsModal open={showEmulators} onClose={() => setShowEmulators(false)} />
      <ScanFolderModal open={showScan} onClose={() => { setShowScan(false); loadGames(); }} />
      <MarketplaceModal open={showMarketplace} onClose={() => setShowMarketplace(false)} />
      {contextMenu && (
        <GameContextMenu
          game={contextMenu.game}
          x={contextMenu.x}
          y={contextMenu.y}
          onClose={() => setContextMenu(null)}
          onPlay={() => launchGame(contextMenu.game.id)}
          onToggleFavorite={() => toggleFavorite(contextMenu.game.id)}
          onEdit={() => setShowEdit(true)}
          onDelete={() => deleteGame(contextMenu.game.id)}
          onChanged={() => loadGames()}
        />
      )}
      {selected && (
        <>
          <EditGameModal open={showEdit} onClose={() => setShowEdit(false)} game={selected} />
          <ScriptsModal open={showScripts} onClose={() => setShowScripts(false)} gameId={selected.id} gameTitle={selected.title} />
          <MetadataSearchModal open={showMetadata} onClose={() => setShowMetadata(false)} gameId={selected.id} gameTitle={selected.title} />
        </>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Sidebar game entry (compact row with cover thumb)
// ---------------------------------------------------------------------------

function SidebarGameEntry({
  game,
  selected,
  onSelect,
  onContextMenu,
}: {
  game: Game;
  selected: boolean;
  onSelect: () => void;
  onContextMenu?: (e: React.MouseEvent) => void;
}) {
  const thumb = gameThumbnailUrl(game);
  return (
    <button
      onClick={onSelect}
      onContextMenu={onContextMenu}
      className={`
        w-full flex items-center gap-2.5 px-2 py-1.5 rounded-lg text-left transition-all duration-150
        ${selected
          ? 'bg-zinc-700/70 border border-zinc-600/50'
          : 'border border-transparent hover:bg-zinc-800/60'}
      `}
    >
      <div className="w-8 h-10 rounded-md overflow-hidden shrink-0 bg-zinc-800">
        {thumb ? (
          <img src={thumb} alt="" className="w-full h-full object-cover" draggable={false} />
        ) : (
          <div className="w-full h-full flex items-center justify-center bg-gradient-to-br from-zinc-700 to-zinc-800">
            <span className="text-[10px] font-bold text-zinc-500">{game.title.charAt(0).toUpperCase()}</span>
          </div>
        )}
      </div>
      <div className="flex-1 min-w-0">
        <p className={`text-xs font-medium truncate ${selected ? 'text-zinc-100' : 'text-zinc-300'}`}>
          {game.title}
        </p>
        <p className="text-[10px] text-zinc-500 truncate">{game.platform}</p>
      </div>
      {game.controller_friendly === true && (
        <Gamepad2 size={11} className="text-emerald-400 shrink-0" />
      )}
      {game.is_favorite && <Heart size={10} className="text-red-400 shrink-0" fill="currentColor" />}
    </button>
  );
}

// ---------------------------------------------------------------------------
// Main detail view for the selected game (full-width hero layout)
// ---------------------------------------------------------------------------

function SelectedGameView({
  game,
  isLaunching,
  launchError,
  onClearError,
  onLaunch,
  onToggleFavorite,
  onEdit,
  onScripts,
  onIdentify,
  onDelete,
  confirmDelete,
  setConfirmDelete,
}: {
  game: Game;
  isLaunching: boolean;
  launchError: string | null;
  onClearError: () => void;
  onLaunch: () => void;
  onToggleFavorite: () => void;
  onEdit: () => void;
  onScripts: () => void;
  onIdentify: () => void;
  onDelete: () => void;
  confirmDelete: boolean;
  setConfirmDelete: (v: boolean) => void;
}) {
  const heroSrc = gameBackgroundUrl(game);
  const coverSrc = gameThumbnailUrl(game);
  const screenshots = useMemo(() => (game.screenshots ?? []).filter(Boolean), [game.screenshots]);

  return (
    <div className="flex flex-col h-full">
      {/* Hero banner with overlay */}
      <div className="relative h-80 shrink-0 overflow-hidden">
        {heroSrc ? (
          <img
            key={heroSrc}
            src={heroSrc}
            alt=""
            className="absolute inset-0 w-full h-full object-cover"
            draggable={false}
          />
        ) : (
          <div className="absolute inset-0 bg-gradient-to-br from-violet-900/30 via-zinc-900 to-zinc-950" />
        )}
        {/* Readability gradients */}
        <div className="absolute inset-0 bg-gradient-to-t from-zinc-950 via-zinc-950/60 to-transparent" />
        <div className="absolute inset-0 bg-gradient-to-r from-zinc-950/40 via-transparent to-transparent" />

        {/* Content overlaid on hero */}
        <div className="absolute inset-x-0 bottom-0 p-8 flex items-end gap-6">
          {/* Cover art */}
          <div className="w-36 h-48 rounded-xl overflow-hidden border-2 border-zinc-600/40 shadow-2xl shrink-0 bg-zinc-900 relative">
            {coverSrc ? (
              <>
                <img src={coverSrc} aria-hidden className="absolute inset-0 w-full h-full object-cover scale-110 blur-md opacity-50 pointer-events-none" />
                <img src={coverSrc} alt={game.title} className="absolute inset-0 w-full h-full object-contain" />
              </>
            ) : (
              <div className="w-full h-full flex items-center justify-center bg-gradient-to-br from-zinc-800 to-zinc-900">
                <span className="text-4xl font-bold text-zinc-600">{game.title.charAt(0).toUpperCase()}</span>
              </div>
            )}
          </div>

          {/* Title + meta + actions */}
          <div className="flex-1 min-w-0 pb-1">
            <h1 className="text-3xl font-bold text-white leading-tight drop-shadow-lg">{game.title}</h1>

            {/* Badges */}
            <div className="flex flex-wrap gap-2 mt-2">
              <span
                className="text-xs px-2.5 py-0.5 rounded-full backdrop-blur-sm border"
                style={{
                  background: `hsl(var(--accent-h) var(--accent-s) 35% / 0.3)`,
                  color: `hsl(var(--accent-h) var(--accent-s) 80%)`,
                  borderColor: `hsl(var(--accent-h) var(--accent-s) 45% / 0.3)`,
                }}
              >
                {game.platform}
              </span>
              {game.genres.slice(0, 4).map((g) => (
                <span key={g} className="text-xs bg-zinc-700/50 text-zinc-300 border border-zinc-600/40 px-2.5 py-0.5 rounded-full backdrop-blur-sm">
                  {g}
                </span>
              ))}
            </div>

            {/* Action row */}
            <div className="flex items-center gap-3 mt-4">
              <button
                onClick={onLaunch}
                disabled={isLaunching}
                className="inline-flex items-center gap-2.5 disabled:opacity-50 text-white px-8 py-2.5 rounded-lg font-bold text-sm transition-colors shadow-lg"
                style={{ background: `hsl(var(--accent-h) var(--accent-s) 45%)` }}
              >
                {isLaunching ? <Spinner size={16} /> : <Play size={16} fill="currentColor" />}
                {isLaunching ? 'Launching…' : 'Play'}
              </button>
              <button
                onClick={onToggleFavorite}
                className={`p-2.5 rounded-lg border transition-colors ${
                  game.is_favorite
                    ? 'bg-red-500/15 border-red-500/30 text-red-400'
                    : 'bg-zinc-800/60 border-zinc-700/50 text-zinc-400 hover:text-red-400 hover:border-red-500/30'
                }`}
                title={game.is_favorite ? 'Remove from Favorites' : 'Add to Favorites'}
              >
                <Heart size={16} fill={game.is_favorite ? 'currentColor' : 'none'} />
              </button>
              <button
                onClick={onEdit}
                className="p-2.5 rounded-lg bg-zinc-800/60 border border-zinc-700/50 text-zinc-400 hover:text-zinc-200 hover:border-zinc-600 transition-colors"
                title="Edit Game"
              >
                <Settings size={16} />
              </button>
            </div>

            {/* Which controller you're about to play with */}
            <PlayWithBar gameId={game.id} className="mt-4 max-w-md" />
          </div>
        </div>
      </div>

      {/* Launch error toast */}
      {launchError && (
        <div className="mx-8 mt-3 flex items-center gap-3 bg-red-900/40 border border-red-700/50 text-red-200 rounded-lg px-4 py-2.5 text-sm">
          <AlertCircle size={16} className="shrink-0" />
          <span className="flex-1">{launchError}</span>
          <button onClick={onClearError} className="text-red-400 hover:text-white transition-colors"><X size={14} /></button>
        </div>
      )}

      {/* Scrollable detail content */}
      <div className="flex-1 overflow-y-auto">
        <div className="max-w-5xl px-8 py-6 space-y-6">
          {/* Stats row */}
          <div className="flex gap-4">
            <StatCard icon={<Clock size={14} />} label="Play Time" value={formatPlayTime(game.play_time_seconds)} />
            <StatCard icon={<Calendar size={14} />} label="Last Played" value={formatLastPlayed(game.last_played_at)} />
            {game.release_year && <StatCard icon={<Calendar size={14} />} label="Released" value={String(game.release_year)} />}
          </div>

          {/* Two-column layout: description left, info right */}
          <div className="flex gap-8">
            {/* Left: description + screenshots */}
            <div className="flex-1 min-w-0 space-y-6">
              {(game.description_html || game.description) && (
                <div>
                  <h3 className="text-xs font-semibold text-zinc-400 uppercase tracking-wider mb-3">About This Game</h3>
                  {game.description_html ? (
                    <div className="max-h-96 overflow-y-auto pr-2 -mr-2">
                      <RichDescription html={game.description_html} />
                    </div>
                  ) : (
                    <p className="text-sm text-zinc-300 leading-relaxed">{game.description}</p>
                  )}
                </div>
              )}

              {/* Screenshots */}
              {screenshots.length > 0 && (
                <div>
                  <h3 className="text-xs font-semibold text-zinc-400 uppercase tracking-wider mb-3">Screenshots</h3>
                  <div className="grid grid-cols-2 lg:grid-cols-3 gap-2">
                    {screenshots.slice(0, 6).map((shot, idx) => {
                      const url = assetUrl(shot);
                      if (!url) return null;
                      return (
                        <img
                          key={shot + idx}
                          src={url}
                          alt={`${game.title} screenshot ${idx + 1}`}
                          className="w-full h-auto rounded-lg object-cover border border-zinc-700/40 hover:border-zinc-500 transition-colors cursor-pointer"
                          draggable={false}
                        />
                      );
                    })}
                  </div>
                </div>
              )}
            </div>

            {/* Right: metadata + actions */}
            <div className="w-64 shrink-0 space-y-5">
              {/* Dev / pub / release */}
              {(game.developers.length > 0 || game.publishers.length > 0) && (
                <div className="bg-zinc-800/40 rounded-xl p-4 border border-zinc-700/30 space-y-3">
                  {game.developers.length > 0 && (
                    <div>
                      <span className="text-[10px] text-zinc-500 uppercase tracking-wider">Developer</span>
                      <p className="text-sm text-zinc-200 mt-0.5">{game.developers.join(', ')}</p>
                    </div>
                  )}
                  {game.publishers.length > 0 && (
                    <div>
                      <span className="text-[10px] text-zinc-500 uppercase tracking-wider">Publisher</span>
                      <p className="text-sm text-zinc-200 mt-0.5">{game.publishers.join(', ')}</p>
                    </div>
                  )}
                </div>
              )}

              {/* Launch config */}
              <div className="bg-zinc-800/40 rounded-xl p-4 border border-zinc-700/30">
                <h4 className="text-[10px] text-zinc-500 uppercase tracking-wider mb-2">Launch Configuration</h4>
                <p className="text-[11px] text-zinc-400 font-mono truncate">{game.executable_path}</p>
                {game.launch_arguments && (
                  <p className="text-[10px] text-zinc-500 font-mono mt-1 truncate">Args: {game.launch_arguments}</p>
                )}
              </div>

              {/* Quick actions */}
              <div className="space-y-1.5">
                <button
                  onClick={onIdentify}
                  className="w-full flex items-center justify-between px-3 py-2.5 rounded-lg bg-violet-600/10 hover:bg-violet-600/20 border border-violet-700/30 transition-colors"
                >
                  <span className="text-xs text-violet-300 font-medium">Identify / Fetch Metadata</span>
                  <Database size={14} className="text-violet-500" />
                </button>
                <button
                  onClick={onScripts}
                  className="w-full flex items-center justify-between px-3 py-2.5 rounded-lg bg-zinc-800/60 hover:bg-zinc-700/60 border border-zinc-700/40 transition-colors"
                >
                  <span className="text-xs text-zinc-300">Pre/Post Scripts</span>
                  <ChevronRight size={14} className="text-zinc-500" />
                </button>
              </div>

              {/* Delete */}
              <div className="pt-2 border-t border-zinc-800/60">
                {confirmDelete ? (
                  <div className="flex gap-2">
                    <Button variant="danger" size="sm" className="flex-1 text-xs" onClick={onDelete}>
                      Confirm Delete
                    </Button>
                    <Button variant="ghost" size="sm" className="text-xs" onClick={() => setConfirmDelete(false)}>
                      Cancel
                    </Button>
                  </div>
                ) : (
                  <button
                    onClick={() => setConfirmDelete(true)}
                    className="flex items-center gap-1.5 text-[11px] text-zinc-600 hover:text-red-400 transition-colors"
                  >
                    <Trash2 size={12} />
                    Remove from library
                  </button>
                )}
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Stat card component
// ---------------------------------------------------------------------------

function StatCard({ icon, label, value }: { icon: React.ReactNode; label: string; value: string }) {
  return (
    <div className="bg-zinc-800/50 rounded-xl px-4 py-3 border border-zinc-700/30 min-w-[120px]">
      <div className="flex items-center gap-1.5 text-zinc-500 text-[10px] uppercase tracking-wider mb-1">
        {icon}
        <span>{label}</span>
      </div>
      <span className="text-sm text-zinc-100 font-semibold">{value}</span>
    </div>
  );
}

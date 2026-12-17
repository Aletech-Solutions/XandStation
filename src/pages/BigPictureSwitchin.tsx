import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { BigPictureCursor } from '../components/bigpicture/BigPictureCursor';
import { ControllerToast } from '../components/bigpicture/ControllerToast';
import {
  X,
  Search,
  Monitor,
  Maximize2,
  Settings as SettingsIcon,
  Star,
  Gamepad2,
  Play,
  User,
  Battery,
  AlertCircle,
  Wifi,
  Power,
  Clock,
  Camera,
  TrendingUp,
  Plus,
  Store,
  Archive,
  Zap,
  Cloud,
  CloudOff,
} from 'lucide-react';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api } from '../api';
import { useLibraryStore } from '../store';
import { quitApp } from '../lib/quitApp';
import { NowPlayingScreen } from '../components/bigpicture/NowPlayingScreen';
import { ReturnToUiDialog } from '../components/bigpicture/ReturnToUiDialog';
import { useController, useGamepad } from '../hooks/useController';
import { useBigPictureAudio } from '../hooks/useBigPictureAudio';
import { useAutoFullscreen } from '../hooks/useAutoFullscreen';
import { useFocusedTrailer } from '../hooks/useFocusedTrailer';
import { useFocusedScreenshots } from '../hooks/useFocusedScreenshots';
import { useDs4WindowsStatus } from '../hooks/useDs4WindowsStatus';
import { useVaultStatus } from '../hooks/useVaultStatus';
import { Spinner } from '../components/ui/Spinner';
import { formatPlayTime, formatLastPlayed } from '../hooks/usePlayTime';
import type { Game } from '../types';
import { assetUrl } from '../utils/assetUrl';
import { gameBackgroundUrl, gameThumbnailUrl } from '../utils/gameImages';
import { RichDescription } from '../components/library/RichDescription';
import { SettingsModal } from '../components/library/SettingsModal';
import { ProfileModal } from '../components/library/ProfileModal';
import { BigPictureMarketplace } from '../components/bigpicture/BigPictureMarketplace';
import { GameStorageSection } from '../components/library/GameStorageSection';
import { PlayWithBar } from '../components/controller/InputDevice';
import { hasDisplayableImage } from '../utils/gameImages';

const SWITCH_CYAN = '#0ab9e6';

type SortMode = 'title' | 'recent' | 'playtime';
type DetailsTab = 'overview' | 'screenshots' | 'about';
const DETAILS_TABS: DetailsTab[] = ['overview', 'screenshots', 'about'];

export function BigPictureSwitchin() {
  const {
    loadGames,
    games,
    setAppMode,
    launchGame,
    stopGame,
    minimizeGame,
    isLaunching,
    launchError,
    clearLaunchError,
    runningGameId,
    searchQuery,
    setSearchQuery,
    toggleFavorite,
    showLaunchSplash,
    profile,
  } = useLibraryStore();

  const [focusedIdx, setFocusedIdx] = useState(0);
  const [showSearch, setShowSearch] = useState(false);
  const [showDetails, setShowDetails] = useState(false);
  const [showTopMenu, setShowTopMenu] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [showProfile, setShowProfile] = useState(false);
  const [showMarketplace, setShowMarketplace] = useState(false);
  const [windowed, setWindowed] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [showReturnDialog, setShowReturnDialog] = useState(false);
  const [now, setNow] = useState(() => new Date());
  const [bgMode, setBgMode] = useState<'trailers' | 'screenshots'>('trailers');
  const [sortMode, setSortMode] = useState<SortMode>('title');
  const [showFavoritesOnly, setShowFavoritesOnly] = useState(false);
  const [showArchivedOnly, setShowArchivedOnly] = useState(false);
  const [detailsTab, setDetailsTab] = useState<DetailsTab>('overview');

  const containerRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const detailsScrollRef = useRef<HTMLDivElement>(null);

  const gamepad = useGamepad();
  const ds4 = useDs4WindowsStatus(true);
  const vault = useVaultStatus(true);
  const { playSlide } = useBigPictureAudio(!runningGameId);
  useAutoFullscreen({ enabled: !windowed });

  useEffect(() => {
    api.rawSetting
      .get('bg_mode')
      .then((v: string | null) => setBgMode(v === 'screenshots' ? 'screenshots' : 'trailers'))
      .catch(console.error);
  }, []);

  useEffect(() => { loadGames(); }, [loadGames]);

  useEffect(() => {
    const t = setInterval(() => setNow(new Date()), 30_000);
    return () => clearInterval(t);
  }, []);

  useEffect(() => {
    if (!launchError) return;
    const t = setTimeout(() => clearLaunchError(), 4000);
    return () => clearTimeout(t);
  }, [launchError, clearLaunchError]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen<void>('return-to-ui', () => {
      if (!useLibraryStore.getState().runningGameId) return;
      const win = getCurrentWindow();
      win.setFocus().catch(() => {});
      win.unminimize().catch(() => {});
      setShowReturnDialog(true);
    }).then((fn) => { unlisten = fn; });
    return () => { unlisten?.(); };
  }, []);

  const visibleGames = useMemo<Game[]>(() => {
    // Archived games sit in cold storage and can't launch until restored,
    // so they're hidden from the normal home grid and only shown when the
    // Archived filter is on.
    let list = showArchivedOnly
      ? games.filter((g) => g.storage_status === 'archived')
      : games.filter((g) => g.storage_status !== 'archived');
    // Hide games that have no displayable image.
    list = list.filter(hasDisplayableImage);
    if (showFavoritesOnly) list = list.filter((g) => g.is_favorite);
    if (searchQuery.trim()) {
      const q = searchQuery.toLowerCase();
      list = list.filter(
        (g) =>
          g.title.toLowerCase().includes(q) ||
          g.genres.some((genre) => genre.toLowerCase().includes(q)) ||
          g.developers.some((d) => d.toLowerCase().includes(q)),
      );
    }
    switch (sortMode) {
      case 'recent':
        return list.sort((a, b) => (b.last_played_at ?? '').localeCompare(a.last_played_at ?? ''));
      case 'playtime':
        return list.sort((a, b) => b.play_time_seconds - a.play_time_seconds);
      default:
        return list.sort((a, b) => a.title.localeCompare(b.title));
    }
  }, [games, searchQuery, sortMode, showFavoritesOnly, showArchivedOnly]);

  useEffect(() => {
    setFocusedIdx((i) => (visibleGames.length === 0 ? 0 : Math.min(i, visibleGames.length - 1)));
  }, [visibleGames.length]);

  const focused = visibleGames[focusedIdx] as Game | undefined;

  const scrollToCard = useCallback((idx: number) => {
    const container = containerRef.current;
    if (!container) return;
    const card = container.children[idx] as HTMLElement | undefined;
    if (!card) return;
    // Scroll the row's own scrollLeft directly rather than
    // card.scrollIntoView(): overflow:hidden ancestors (html/body/#root
    // here) are still valid scroll containers per spec, so `inline:
    // 'center'` could walk all the way up and shift the whole page's
    // scroll offset instead of just this row's.
    const target = card.offsetLeft - (container.clientWidth - card.clientWidth) / 2;
    container.scrollTo({ left: Math.max(0, target), behavior: 'smooth' });
  }, []);

  const handleAction = useCallback(
    (action: string) => {
      if (showSearch) {
        if (action === 'back') { setShowSearch(false); setSearchQuery(''); }
        return;
      }
      if (showSettings) {
        if (action === 'back') setShowSettings(false);
        return;
      }
      if (showMarketplace) {
        if (action === 'back') setShowMarketplace(false);
        return;
      }
      if (showDetails) {
        if (action === 'back' || action === 'up') setShowDetails(false);
        if (action === 'confirm' && focused) { setShowDetails(false); launchGame(focused.id); }
        if (action === 'left') {
          setDetailsTab((t) => {
            const idx = DETAILS_TABS.indexOf(t);
            return DETAILS_TABS[Math.max(0, idx - 1)];
          });
        }
        if (action === 'right') {
          setDetailsTab((t) => {
            const idx = DETAILS_TABS.indexOf(t);
            return DETAILS_TABS[Math.min(DETAILS_TABS.length - 1, idx + 1)];
          });
        }
        if (action === 'down') {
          detailsScrollRef.current?.scrollBy({ top: 280, behavior: 'smooth' });
        }
        return;
      }
      if (showTopMenu) {
        // Back / Triangle both just dismiss the menu — exiting to desktop
        // is an explicit menu item, not an implicit side effect of closing.
        if (action === 'back' || action === 'topMenu') setShowTopMenu(false);
        return;
      }
      if (showProfile) {
        if (action === 'back') setShowProfile(false);
        return;
      }

      switch (action) {
        case 'left':
          setFocusedIdx((i) => {
            const next = Math.max(0, i - 1);
            if (next !== i) { playSlide(); scrollToCard(next); }
            return next;
          });
          break;
        case 'right':
          setFocusedIdx((i) => {
            const next = Math.min(visibleGames.length - 1, i + 1);
            if (next !== i) { playSlide(); scrollToCard(next); }
            return next;
          });
          break;
        case 'down':
        case 'confirm':
          if (focused) { setShowDetails(true); setDetailsTab('overview'); }
          break;
        case 'details':
          if (focused) { setShowDetails(true); setDetailsTab('overview'); }
          break;
        case 'topMenu':
          setShowTopMenu(true);
          break;
        case 'options':
          setAppMode('desktop');
          break;
        case 'start':
          setShowSearch(true);
          setTimeout(() => searchRef.current?.focus(), 50);
          break;
      }
    },
    [focused, launchGame, playSlide, scrollToCard, setAppMode, setSearchQuery,
      showDetails, showProfile, showSearch, showSettings, showMarketplace, showTopMenu, visibleGames.length],
  );

  useController({ onAction: handleAction, enabled: !showLaunchSplash && !runningGameId });

  const heroUrl = focused ? gameBackgroundUrl(focused) : undefined;
  const prevHeroUrlRef = useRef<string | undefined>(undefined);
  const prevHeroUrl = prevHeroUrlRef.current;
  useEffect(() => { if (heroUrl) prevHeroUrlRef.current = heroUrl; }, [heroUrl]);

  const bgActive = !!(focused && !showDetails && !showSearch && !showTopMenu && !showSettings && !showMarketplace);
  const trailerCandidate = bgActive && bgMode === 'trailers' ? focused?.id : undefined;
  const trailer = useFocusedTrailer(trailerCandidate);
  const ssScreenshots = bgActive && bgMode === 'screenshots' ? focused?.screenshots : undefined;
  const slideshow = useFocusedScreenshots(ssScreenshots, bgActive && bgMode === 'screenshots');
  const bgReady = bgMode === 'trailers' ? trailer.ready : slideshow.ready;

  const runningGame = useMemo(
    () => (runningGameId ? games.find((g) => g.id === runningGameId) : undefined),
    [runningGameId, games],
  );

  const handleShowReturnDialog = useCallback(() => { setShowReturnDialog(true); }, []);

  const handleStopGame = useCallback(async () => {
    if (!runningGame) return;
    setStopping(true);
    setShowReturnDialog(false);
    try { await stopGame(runningGame.id); } catch { /* game-exited will clear */ } finally { setStopping(false); }
  }, [runningGame, stopGame]);

  const handleMinimizeGame = useCallback(async () => {
    if (!runningGame) return;
    setShowReturnDialog(false);
    try { await minimizeGame(runningGame.id); } catch { /* non-fatal */ }
  }, [runningGame, minimizeGame]);

  const handleCancelReturn = useCallback(() => { setShowReturnDialog(false); }, []);

  useEffect(() => { if (!runningGameId) setShowReturnDialog(false); }, [runningGameId]);

  if (runningGame) {
    return (
      <>
        <NowPlayingScreen game={runningGame} onShowDialog={handleShowReturnDialog} stopping={stopping} kind={gamepad.kind} />
        {showReturnDialog && (
          <ReturnToUiDialog
            gameName={runningGame.title}
            kind={gamepad.kind}
            onClose={handleStopGame}
            onMinimize={handleMinimizeGame}
            onCancel={handleCancelReturn}
          />
        )}
      </>
    );
  }

  const timeStr = now.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  const avatarSrc = profile?.avatar_path ? assetUrl(profile.avatar_path) : undefined;

  return (
    <div className="fixed inset-0 text-white flex overflow-hidden" style={{ background: '#2d2d2d', cursor: 'none' }}>
      {/* -------- Background -------- */}
      <div className="absolute inset-0">
        <div className="absolute inset-0 bg-gradient-to-b from-[#3a3a4a] to-[#1a1a2e]" />
        {prevHeroUrl && prevHeroUrl !== heroUrl && (
          <img key={`prev-${prevHeroUrl}`} src={prevHeroUrl} alt="" aria-hidden className="absolute inset-0 w-full h-full object-cover transition-opacity duration-700" style={{ opacity: 0 }} draggable={false} />
        )}
        {heroUrl && (
          <img key={heroUrl} src={heroUrl} alt="" aria-hidden className="absolute inset-0 w-full h-full object-cover transition-opacity duration-700" style={{ opacity: bgReady ? 0 : 1 }} draggable={false} />
        )}
        {trailer.url && (
          <video key={trailer.url} src={trailer.url} autoPlay muted loop playsInline className="absolute inset-0 w-full h-full object-cover transition-opacity duration-700" style={{ opacity: trailer.ready ? 1 : 0 }} aria-hidden />
        )}
        {slideshow.ready && (
          <>
            {slideshow.url && <img key={slideshow.url} src={slideshow.url} alt="" aria-hidden className="absolute inset-0 w-full h-full object-cover transition-opacity duration-1000" style={{ opacity: slideshow.showNext ? 0 : 1 }} draggable={false} />}
            {slideshow.nextUrl && <img key={slideshow.nextUrl} src={slideshow.nextUrl} alt="" aria-hidden className="absolute inset-0 w-full h-full object-cover transition-opacity duration-1000" style={{ opacity: slideshow.showNext ? 1 : 0 }} draggable={false} />}
          </>
        )}
        <div className="absolute inset-0 bg-black/30" />
        <div className="absolute inset-0 bg-gradient-to-t from-black/80 via-black/20 to-transparent" />
      </div>

      {/* -------- Launch error toast -------- */}
      {launchError && (
        <div className="absolute top-4 left-1/2 -translate-x-1/2 z-[60] flex items-center gap-3 bg-red-900/90 border border-red-700 text-red-100 rounded-2xl px-5 py-3 shadow-2xl backdrop-blur-sm max-w-lg">
          <AlertCircle size={18} className="shrink-0" />
          <span className="text-sm">{launchError}</span>
          <button onClick={clearLaunchError} className="ml-2 text-red-300 hover:text-white"><X size={16} /></button>
        </div>
      )}

      {/* ======== LEFT SIDEBAR ======== */}
      <aside className="relative z-20 w-[72px] shrink-0 flex flex-col items-center justify-between py-5 bg-black/25">
        {/* User avatars */}
        <div className="flex flex-col items-center gap-3">
          <button
            onClick={() => setShowProfile(true)}
            className="w-12 h-12 rounded-full overflow-hidden bg-red-500 flex items-center justify-center shadow-lg ring-2 ring-white/20 hover:ring-white/50 transition-all"
            title={profile?.name || 'Profile'}
          >
            {avatarSrc ? (
              <img src={avatarSrc} alt="" className="w-full h-full object-cover" draggable={false} />
            ) : (
              <User size={22} className="text-white" />
            )}
          </button>
          <div className="w-10 h-10 rounded-full bg-emerald-600 flex items-center justify-center opacity-40 ring-1 ring-white/10">
            <User size={18} />
          </div>
          <div className="w-10 h-10 rounded-full bg-amber-500 flex items-center justify-center opacity-40 ring-1 ring-white/10">
            <User size={18} />
          </div>
        </div>

        {/* Bottom action icons */}
        <div className="flex flex-col items-center gap-3">
          <SidebarIcon
            icon={<Search size={18} />}
            color="bg-red-600"
            hoverColor="hover:bg-red-500"
            title="Search"
            onClick={() => { setShowSearch(true); setTimeout(() => searchRef.current?.focus(), 50); }}
          />
          <SidebarIcon
            icon={<Star size={18} fill={showFavoritesOnly ? 'currentColor' : 'none'} />}
            color={showFavoritesOnly ? 'bg-amber-500' : 'bg-emerald-700'}
            hoverColor={showFavoritesOnly ? 'hover:bg-amber-400' : 'hover:bg-emerald-600'}
            title={showFavoritesOnly ? 'Show All Games' : 'Show Favorites'}
            onClick={() => setShowFavoritesOnly((f) => !f)}
          />
          <SidebarIcon
            icon={<Archive size={18} />}
            color={showArchivedOnly ? 'bg-sky-500' : 'bg-emerald-700'}
            hoverColor={showArchivedOnly ? 'hover:bg-sky-400' : 'hover:bg-emerald-600'}
            title={showArchivedOnly ? 'Show Library' : 'Show Archived'}
            onClick={() => setShowArchivedOnly((a) => !a)}
          />
          <SidebarIcon
            icon={<Store size={18} />}
            color="bg-sky-600"
            hoverColor="hover:bg-sky-500"
            title="Marketplace"
            onClick={() => setShowMarketplace(true)}
          />
          <SidebarIcon
            icon={<SettingsIcon size={18} />}
            color="bg-zinc-600"
            hoverColor="hover:bg-zinc-500"
            title="Settings"
            onClick={() => setShowSettings(true)}
          />
          <SidebarIcon
            icon={<Power size={18} />}
            color="bg-orange-600"
            hoverColor="hover:bg-orange-500"
            title="Exit to Desktop"
            onClick={() => setAppMode('desktop')}
          />
        </div>
      </aside>

      {/* ======== MAIN CONTENT ======== */}
      <div className="flex-1 flex flex-col min-w-0 relative">
        {/* -------- Top bar -------- */}
        <header className="relative z-10 flex items-center justify-between px-8 pt-5 pb-2">
          <div className="flex items-center gap-3">
            <TopBarIcon
              icon={<Clock size={16} />}
              color="bg-red-500"
              active={sortMode === 'recent'}
              title="Recently Played"
              onClick={() => setSortMode((m) => m === 'recent' ? 'title' : 'recent')}
            />
            <TopBarIcon
              icon={<TrendingUp size={16} />}
              color="bg-amber-500"
              active={sortMode === 'playtime'}
              title="Most Played"
              onClick={() => setSortMode((m) => m === 'playtime' ? 'title' : 'playtime')}
            />
            <TopBarIcon
              icon={<Camera size={16} />}
              color="bg-sky-500"
              active={false}
              title="Screenshots"
              onClick={() => {
                if (focused) { setShowDetails(true); setDetailsTab('screenshots'); }
              }}
            />
          </div>

          <div className="flex items-center gap-3 text-zinc-200">
            {ds4.configured && (
              <div
                title={
                  ds4.running
                    ? 'DS4Windows is running — DualShock/DualSense pads are translated to a virtual Xbox controller'
                    : 'DS4Windows is configured but not running — turn it on in Settings → Controller Compatibility'
                }
                className={[
                  'flex items-center gap-1.5',
                  ds4.running ? 'text-emerald-300' : 'text-zinc-500',
                ].join(' ')}
              >
                <Zap size={15} className={ds4.running ? 'fill-current' : ''} />
                <span className="text-[10px] font-semibold uppercase tracking-wide">
                  Controller Emulation {ds4.running ? 'ON' : 'OFF'}
                </span>
              </div>
            )}
            {vault.configured && (
              <div
                title={
                  vault.online
                    ? 'Vault node is online — archive, restore and the marketplace are available'
                    : 'Vault node is offline — cold storage is unreachable right now'
                }
                className={[
                  'flex items-center gap-1.5',
                  vault.online ? 'text-emerald-300' : 'text-zinc-500',
                ].join(' ')}
              >
                {vault.online ? <Cloud size={15} /> : <CloudOff size={15} />}
                <span className="text-[10px] font-semibold uppercase tracking-wide">
                  Vault {vault.online ? 'Online' : 'Offline'}
                </span>
              </div>
            )}
            <span className="text-base font-semibold tabular-nums">{timeStr}</span>
            <Wifi size={16} className="text-zinc-300" />
            <span className="text-sm tabular-nums">100%</span>
            <Battery size={18} className="text-emerald-400" />
          </div>
        </header>

        {/* -------- Game title display -------- */}
        <div className="relative z-10 px-8 pt-6 pb-1">
          {focused && (
            <div className="flex items-center gap-3">
              <div className="w-8 h-8 rounded bg-zinc-700/80 flex items-center justify-center shrink-0">
                <Gamepad2 size={16} className="text-zinc-300" />
              </div>
              <h2 className="text-xl font-semibold text-white truncate max-w-[60vw]">{focused.title}</h2>
            </div>
          )}
        </div>

        {/* -------- Game card carousel -------- */}
        <div className="flex-1 min-h-0 flex items-end relative z-10 pb-4">
          <div
            ref={containerRef}
            className="flex items-end gap-3 overflow-x-auto px-8 pb-2 scroll-smooth"
            style={{ scrollbarWidth: 'none' }}
          >
            {visibleGames.length === 0 ? (
              <div className="flex flex-col items-center gap-3 text-zinc-400 py-12 w-full">
                <p className="text-2xl font-semibold">No games found</p>
                <p className="text-sm text-zinc-500">Add games through Settings or Desktop mode.</p>
              </div>
            ) : (
              visibleGames.map((game, idx) => (
                <SwitchinCard
                  key={game.id}
                  game={game}
                  focused={idx === focusedIdx}
                  running={runningGameId === game.id}
                  avatarSrc={avatarSrc}
                  onClick={() => {
                    if (idx === focusedIdx) {
                      setShowDetails(true);
                      setDetailsTab('overview');
                    } else {
                      playSlide();
                      setFocusedIdx(idx);
                      scrollToCard(idx);
                    }
                  }}
                />
              ))
            )}
          </div>
        </div>

        {/* -------- Bottom action bar -------- */}
        <footer className="relative z-10 flex items-center justify-between px-8 py-3 bg-black/50">
          <div className="flex items-center gap-8">
            <SwitchHint
              glyph="A"
              label={runningGameId === focused?.id ? 'Continue' : 'Select'}
              onClick={() => {
                if (focused) {
                  if (runningGameId === focused.id) {
                    launchGame(focused.id);
                  } else {
                    setShowDetails(true);
                    setDetailsTab('overview');
                  }
                }
              }}
            />
            {runningGameId && (
              <SwitchHint
                glyph="X"
                label="Close Software"
                onClick={async () => { if (runningGameId) await stopGame(runningGameId); }}
              />
            )}
            <SwitchHint
              glyph="+"
              label="Options"
              onClick={() => setShowTopMenu(true)}
            />
          </div>
          <SwitchConsoleIcon />
        </footer>
      </div>

      {/* ======== OVERLAYS ======== */}

      {/* Search overlay */}
      <AnimatePresence>
        {showSearch && (
          <motion.div
            key="search-overlay"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.2 }}
            className="absolute inset-0 z-40 flex flex-col"
            style={{ background: '#2d2d2d' }}
          >
            <div className="flex items-center gap-4 px-8 pt-6 pb-4 border-b border-white/10">
              <button
                onClick={() => { setShowSearch(false); setSearchQuery(''); }}
                className="w-10 h-10 rounded-full bg-zinc-700 flex items-center justify-center hover:bg-zinc-600 transition-colors"
              >
                <X size={18} />
              </button>
              <div className="flex-1 flex items-center gap-3 bg-zinc-800 rounded-lg px-4 py-3 border border-zinc-600/50">
                <Search size={18} className="text-zinc-400 shrink-0" />
                <input
                  ref={searchRef}
                  className="bg-transparent text-white text-lg outline-none flex-1 placeholder-zinc-500"
                  placeholder="Search games…"
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Escape') { setShowSearch(false); setSearchQuery(''); }
                    if (e.key === 'Enter') setShowSearch(false);
                  }}
                  autoFocus
                />
                {searchQuery && (
                  <button onClick={() => setSearchQuery('')} className="text-zinc-400 hover:text-white">
                    <X size={16} />
                  </button>
                )}
              </div>
            </div>

            <div className="flex-1 overflow-y-auto px-8 py-6" style={{ scrollbarWidth: 'none' }}>
              {searchQuery.trim() ? (
                <div className="grid grid-cols-[repeat(auto-fill,minmax(160px,1fr))] gap-4">
                  {visibleGames.map((game) => {
                    const thumb = gameThumbnailUrl(game);
                    return (
                      <button
                        key={game.id}
                        onClick={() => {
                          const idx = visibleGames.indexOf(game);
                          setFocusedIdx(idx >= 0 ? idx : 0);
                          setShowSearch(false);
                        }}
                        className="flex flex-col gap-2 group text-left"
                      >
                        <div className="aspect-[3/4] rounded-lg overflow-hidden bg-zinc-800 ring-1 ring-white/10 group-hover:ring-2 group-hover:ring-cyan-400 transition-all">
                          {thumb ? (
                            <img src={thumb} alt={game.title} className="w-full h-full object-cover" draggable={false} />
                          ) : (
                            <div className="w-full h-full flex items-center justify-center bg-gradient-to-br from-zinc-700 to-zinc-900">
                              <span className="text-3xl font-bold text-zinc-500">{game.title.charAt(0).toUpperCase()}</span>
                            </div>
                          )}
                        </div>
                        <p className="text-xs text-zinc-300 truncate group-hover:text-white transition-colors">{game.title}</p>
                      </button>
                    );
                  })}
                </div>
              ) : (
                <p className="text-zinc-500 text-center pt-12">Type to search your library…</p>
              )}
            </div>

            <div className="flex items-center justify-between px-8 py-3 bg-black/50 border-t border-white/10">
              <SwitchHint glyph="B" label="Back" onClick={() => { setShowSearch(false); setSearchQuery(''); }} />
              <SwitchConsoleIcon />
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Details overlay */}
      <AnimatePresence>
        {showDetails && focused && (
          <motion.div
            key="details-overlay"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.2 }}
            className="absolute inset-0 z-50"
          >
            <DetailsPage
              game={focused}
              isLaunching={isLaunching}
              running={runningGameId === focused.id}
              scrollRef={detailsScrollRef}
              activeTab={detailsTab}
              onTabChange={setDetailsTab}
              onClose={() => setShowDetails(false)}
              onLaunch={() => { setShowDetails(false); launchGame(focused.id); }}
              onToggleFavorite={() => toggleFavorite(focused.id)}
              onStorageChanged={() => loadGames()}
            />
          </motion.div>
        )}
      </AnimatePresence>

      {/* Options menu overlay */}
      <AnimatePresence>
        {showTopMenu && (
          <motion.div
            key="top-menu-overlay"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.2 }}
            className="absolute inset-0 z-50"
          >
            <OptionsMenu
              onClose={() => setShowTopMenu(false)}
              onDesktop={() => setAppMode('desktop')}
              onSearch={() => { setShowTopMenu(false); setShowSearch(true); setTimeout(() => searchRef.current?.focus(), 50); }}
              onSettings={() => { setShowTopMenu(false); setShowSettings(true); }}
              onMarketplace={() => { setShowTopMenu(false); setShowMarketplace(true); }}
              onProfile={() => { setShowTopMenu(false); setShowProfile(true); }}
              onToggleWindowed={() => { setShowTopMenu(false); setWindowed((w) => !w); }}
              windowed={windowed}
            />
          </motion.div>
        )}
      </AnimatePresence>

      {/* Settings & Profile modals */}
      <SettingsModal
        open={showSettings}
        onClose={() => {
          setShowSettings(false);
          api.rawSetting
            .get('bg_mode')
            .then((v: string | null) => setBgMode(v === 'screenshots' ? 'screenshots' : 'trailers'))
            .catch(console.error);
        }}
      />
      <ProfileModal open={showProfile} onClose={() => setShowProfile(false)} />
      <BigPictureMarketplace open={showMarketplace} onClose={() => setShowMarketplace(false)} />

      <BigPictureCursor />
      <ControllerToast />
    </div>
  );
}

/* ================================================================
   SIDEBAR ICON
   ================================================================ */

function SidebarIcon({
  icon,
  color,
  hoverColor,
  title,
  onClick,
}: {
  icon: React.ReactNode;
  color: string;
  hoverColor: string;
  title: string;
  onClick: () => void;
}) {
  return (
    <button
      onClick={onClick}
      title={title}
      className={`w-10 h-10 rounded-full ${color} ${hoverColor} flex items-center justify-center text-white shadow-md transition-colors`}
    >
      {icon}
    </button>
  );
}

/* ================================================================
   TOP BAR ICON
   ================================================================ */

function TopBarIcon({
  icon,
  color,
  active,
  title,
  onClick,
}: {
  icon: React.ReactNode;
  color: string;
  active: boolean;
  title: string;
  onClick: () => void;
}) {
  return (
    <button
      onClick={onClick}
      title={title}
      className={[
        'w-9 h-9 rounded-lg flex items-center justify-center text-white shadow transition-all',
        active ? `${color} ring-2 ring-white/60 scale-110` : `${color}/70 hover:${color} hover:scale-105`,
      ].join(' ')}
    >
      {icon}
    </button>
  );
}

/* ================================================================
   SWITCH GAME CARD
   ================================================================ */

function SwitchinCard({
  game,
  focused,
  running = false,
  avatarSrc,
  onClick,
}: {
  game: Game;
  focused: boolean;
  running?: boolean;
  avatarSrc?: string;
  onClick: () => void;
}) {
  const thumb = gameThumbnailUrl(game);
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [thumb]);

  return (
    <motion.div
      layout
      animate={{
        scale: focused ? 1 : 0.85,
        opacity: focused ? 1 : 0.65,
      }}
      transition={{ type: 'spring', stiffness: 350, damping: 28 }}
      onClick={onClick}
      className="relative shrink-0 select-none cursor-pointer"
      style={{ width: focused ? 220 : 150 }}
    >
      <div
        className="w-full aspect-[3/4] rounded-xl overflow-hidden bg-zinc-800/80"
        style={focused ? {
          boxShadow: `0 0 24px ${SWITCH_CYAN}60, 0 0 48px ${SWITCH_CYAN}30`,
          border: `3px solid ${SWITCH_CYAN}`,
        } : {
          border: '2px solid rgba(255,255,255,0.08)',
        }}
      >
        {thumb && !failed ? (
          <img src={thumb} alt={game.title} className="w-full h-full object-cover" draggable={false} onError={() => setFailed(true)} />
        ) : (
          <div className="w-full h-full flex items-center justify-center bg-gradient-to-br from-zinc-700 to-zinc-900">
            <span className="text-4xl font-extrabold text-zinc-500">{game.title.charAt(0).toUpperCase()}</span>
          </div>
        )}

        {/* Currently Playing badge */}
        {focused && (
          <div className="absolute bottom-0 left-0 right-0 flex items-center gap-2 px-3 py-2 bg-gradient-to-t from-black/80 to-transparent">
            <div className="w-6 h-6 rounded-full bg-red-500 overflow-hidden flex items-center justify-center shrink-0 ring-1 ring-white/30">
              {avatarSrc ? (
                <img src={avatarSrc} alt="" className="w-full h-full object-cover" draggable={false} />
              ) : (
                <User size={12} className="text-white" />
              )}
            </div>
            <span className="text-[10px] font-semibold text-white">
              {running ? 'Currently Playing' : 'Selected'}
            </span>
          </div>
        )}
      </div>

      {game.is_favorite && (
        <div className="absolute top-2 left-2">
          <Star size={14} className="text-yellow-400 drop-shadow" fill="currentColor" />
        </div>
      )}
      {game.controller_friendly === true && (
        <div className="absolute bottom-2 right-2 bg-black/60 rounded-md p-1 backdrop-blur-sm" title="Controller friendly">
          <Gamepad2 size={13} className="text-emerald-400" />
        </div>
      )}
      {running && (
        <div className="absolute top-2 right-2 w-3 h-3 rounded-full bg-emerald-400 ring-2 ring-emerald-500/50 animate-pulse" />
      )}
    </motion.div>
  );
}

/* ================================================================
   SWITCH BUTTON HINT (A/B/X/Y/+)
   ================================================================ */

function SwitchHint({
  glyph,
  label,
  onClick,
}: {
  glyph: string;
  label: string;
  onClick?: () => void;
}) {
  const isPlus = glyph === '+';
  return (
    <button
      onClick={onClick}
      className="flex items-center gap-2 text-zinc-300 hover:text-white transition-colors text-xs font-medium"
    >
      {isPlus ? (
        <span className="w-5 h-5 rounded-full border border-zinc-400 flex items-center justify-center text-[11px]">
          <Plus size={12} />
        </span>
      ) : (
        <span className="w-5 h-5 rounded-full bg-zinc-600 flex items-center justify-center text-[10px] font-bold">
          {glyph}
        </span>
      )}
      <span>{label}</span>
    </button>
  );
}

/* ================================================================
   SWITCH CONSOLE ICON
   ================================================================ */

function SwitchConsoleIcon() {
  return (
    <svg width="48" height="28" viewBox="0 0 48 28" fill="none" className="text-zinc-500 opacity-60">
      <rect x="0" y="0" width="16" height="28" rx="8" fill="currentColor" />
      <rect x="32" y="0" width="16" height="28" rx="8" fill="currentColor" />
      <rect x="14" y="3" width="20" height="22" rx="2" fill="currentColor" />
      <rect x="15.5" y="4.5" width="17" height="19" rx="1.5" fill="#2d2d2d" />
      <circle cx="8" cy="10" r="2.5" fill="#2d2d2d" />
      <circle cx="40" cy="18" r="2.5" fill="#2d2d2d" />
      <rect x="6" y="15" width="4" height="1.2" rx="0.6" fill="#2d2d2d" />
      <rect x="7.4" y="13.6" width="1.2" height="4" rx="0.6" fill="#2d2d2d" />
      <rect x="38" y="10.5" width="4" height="1.2" rx="0.6" fill="#2d2d2d" />
      <rect x="37.5" y="8" width="1.2" height="1.2" rx="0.3" fill="#2d2d2d" />
      <rect x="41.3" y="12" width="1.2" height="1.2" rx="0.3" fill="#2d2d2d" />
      <rect x="39.4" y="8" width="1.2" height="1.2" rx="0.3" fill="#2d2d2d" />
    </svg>
  );
}

/* ================================================================
   DETAILS PAGE (Nintendo Switch Profile-page style)
   ================================================================ */

function DetailsPage({
  game,
  isLaunching,
  running,
  scrollRef,
  activeTab,
  onTabChange,
  onClose,
  onLaunch,
  onToggleFavorite,
  onStorageChanged,
}: {
  game: Game;
  isLaunching: boolean;
  running: boolean;
  scrollRef: React.RefObject<HTMLDivElement | null>;
  activeTab: DetailsTab;
  onTabChange: (tab: DetailsTab) => void;
  onClose: () => void;
  onLaunch: () => void;
  onToggleFavorite: () => void;
  onStorageChanged?: () => void;
}) {
  const coverSrc = gameThumbnailUrl(game);
  const screenshots = (game.screenshots ?? []).filter(Boolean);

  const tabLabels: Record<DetailsTab, string> = {
    overview: 'Overview',
    screenshots: `Screenshots${screenshots.length ? ` (${screenshots.length})` : ''}`,
    about: 'About',
  };

  return (
    <div className="absolute inset-0 flex flex-col" style={{ background: '#2d2d2d' }}>
      {/* Header */}
      <div className="flex items-center gap-4 px-6 py-4 border-b border-white/10 shrink-0">
        <button
          onClick={onClose}
          className="w-9 h-9 rounded-full bg-zinc-700 flex items-center justify-center hover:bg-zinc-600 transition-colors shrink-0"
        >
          <X size={16} />
        </button>
        <div className="w-9 h-9 rounded bg-zinc-700 flex items-center justify-center shrink-0 overflow-hidden">
          {coverSrc ? (
            <img src={coverSrc} alt="" className="w-full h-full object-cover" draggable={false} />
          ) : (
            <Gamepad2 size={16} className="text-zinc-400" />
          )}
        </div>
        <h1 className="text-lg font-semibold text-white truncate">{game.title}</h1>
      </div>

      {/* Body: left sidebar + right content */}
      <div className="flex-1 flex min-h-0">
        {/* Left sidebar menu */}
        <nav className="w-[200px] shrink-0 py-4 px-3 border-r border-white/5 overflow-y-auto" style={{ scrollbarWidth: 'none' }}>
          {DETAILS_TABS.map((tab) => (
            <button
              key={tab}
              onClick={() => onTabChange(tab)}
              className={[
                'w-full text-left px-4 py-3 rounded-lg text-sm font-medium transition-colors mb-1',
                activeTab === tab
                  ? 'text-white'
                  : 'text-zinc-400 hover:text-white hover:bg-white/5',
              ].join(' ')}
              style={activeTab === tab ? {
                background: `${SWITCH_CYAN}18`,
                borderLeft: `3px solid ${SWITCH_CYAN}`,
              } : { borderLeft: '3px solid transparent' }}
            >
              {tabLabels[tab]}
            </button>
          ))}

          <div className="mt-6 pt-4 border-t border-white/5 space-y-1">
            <PlayWithBar gameId={game.id} tone="bigpicture" iconsOnly className="px-1 pb-2" />
            <button
              onClick={onLaunch}
              disabled={isLaunching || running}
              className="w-full flex items-center gap-3 px-4 py-3 rounded-lg text-sm font-medium text-emerald-400 hover:bg-white/5 transition-colors disabled:opacity-50"
            >
              {isLaunching ? <Spinner size={16} /> : <Play size={16} fill="currentColor" />}
              {running ? 'Running' : isLaunching ? 'Launching…' : 'Play'}
            </button>
            <button
              onClick={onToggleFavorite}
              className="w-full flex items-center gap-3 px-4 py-3 rounded-lg text-sm font-medium text-zinc-400 hover:text-yellow-400 hover:bg-white/5 transition-colors"
            >
              <Star size={16} fill={game.is_favorite ? 'currentColor' : 'none'} className={game.is_favorite ? 'text-yellow-400' : ''} />
              {game.is_favorite ? 'Unfavorite' : 'Favorite'}
            </button>
          </div>
        </nav>

        {/* Right content area */}
        <div ref={scrollRef} className="flex-1 overflow-y-auto px-8 py-6" style={{ scrollbarWidth: 'none' }}>
          {activeTab === 'overview' && (
            <OverviewTab game={game} coverSrc={coverSrc} running={running} onStorageChanged={onStorageChanged} />
          )}
          {activeTab === 'screenshots' && (
            <ScreenshotsTab game={game} screenshots={screenshots} />
          )}
          {activeTab === 'about' && (
            <AboutTab game={game} />
          )}
        </div>
      </div>

      {/* Bottom bar */}
      <div className="flex items-center justify-between px-6 py-3 bg-black/40 border-t border-white/10 shrink-0">
        <div className="flex items-center gap-6">
          <SwitchHint glyph="B" label="Back" onClick={onClose} />
          <SwitchHint glyph="A" label="Play" onClick={onLaunch} />
        </div>
        <SwitchConsoleIcon />
      </div>
    </div>
  );
}

/* ---- Overview tab ---- */

function OverviewTab({
  game,
  coverSrc,
  running,
  onStorageChanged,
}: {
  game: Game;
  coverSrc?: string;
  running: boolean;
  onStorageChanged?: () => void;
}) {
  return (
    <div className="flex gap-8">
      {/* Cover image */}
      <div className="shrink-0">
        {coverSrc ? (
          <img
            src={coverSrc}
            alt={game.title}
            className="w-48 aspect-[3/4] rounded-xl object-cover border border-white/10 shadow-lg"
            draggable={false}
          />
        ) : (
          <div className="w-48 aspect-[3/4] rounded-xl bg-gradient-to-br from-zinc-700 to-zinc-900 flex items-center justify-center border border-white/10">
            <span className="text-5xl font-extrabold text-zinc-500">{game.title.charAt(0).toUpperCase()}</span>
          </div>
        )}
      </div>

      {/* Info */}
      <div className="flex-1 min-w-0">
        <h2 className="text-3xl font-bold text-white mb-1">{game.title}</h2>
        {(game.developers.length > 0 || game.release_year) && (
          <p className="text-sm text-zinc-400 mb-4">
            {game.developers.join(', ')}
            {game.developers.length > 0 && game.release_year ? ' · ' : ''}
            {game.release_year ?? ''}
          </p>
        )}
        {game.platform && (
          <p className="text-xs text-zinc-500 uppercase tracking-wider mb-6">{game.platform}</p>
        )}

        {/* Status badges */}
        {running && (
          <div className="inline-flex items-center gap-2 bg-emerald-900/40 border border-emerald-700/50 text-emerald-300 rounded-lg px-3 py-1.5 text-xs font-medium mb-6">
            <span className="w-2 h-2 rounded-full bg-emerald-400 animate-pulse" />
            Running
          </div>
        )}

        {/* Play activity section */}
        <div className="mb-6">
          <div className="flex items-center gap-2 mb-3">
            <div className="w-1 h-4 rounded-full" style={{ background: SWITCH_CYAN }} />
            <h3 className="text-sm font-semibold text-zinc-300">Play Activity</h3>
          </div>
          <div className="grid grid-cols-2 gap-4">
            <InfoBlock label="Total Play Time" value={formatPlayTime(game.play_time_seconds)} />
            <InfoBlock label="Last Played" value={formatLastPlayed(game.last_played_at)} />
            {game.release_year && <InfoBlock label="Released" value={String(game.release_year)} />}
            {game.publishers.length > 0 && <InfoBlock label="Publisher" value={game.publishers.join(', ')} />}
          </div>
        </div>

        {/* Genres */}
        {game.genres.length > 0 && (
          <div className="flex flex-wrap gap-2">
            {game.genres.map((g) => (
              <span key={g} className="text-xs px-3 py-1 rounded-full bg-zinc-800 border border-zinc-600/40 text-zinc-300">{g}</span>
            ))}
          </div>
        )}

        {/* Favorite status */}
        {game.is_favorite && (
          <div className="mt-4 inline-flex items-center gap-1 text-yellow-400 text-xs font-medium">
            <Star size={12} fill="currentColor" /> Favorite
          </div>
        )}

        {/* Cold storage (XandVault) */}
        <div className="mt-6 max-w-md">
          <GameStorageSection game={game} onChanged={onStorageChanged} />
        </div>
      </div>
    </div>
  );
}

/* ---- Screenshots tab ---- */

function ScreenshotsTab({ game, screenshots }: { game: Game; screenshots: string[] }) {
  if (screenshots.length === 0) {
    return <p className="text-zinc-500 text-center pt-12">No screenshots available for {game.title}.</p>;
  }
  return (
    <div>
      <div className="flex items-center gap-2 mb-4">
        <div className="w-1 h-4 rounded-full" style={{ background: SWITCH_CYAN }} />
        <h3 className="text-sm font-semibold text-zinc-300">Screenshots</h3>
      </div>
      <div className="grid grid-cols-2 gap-3">
        {screenshots.map((shot, idx) => {
          const url = assetUrl(shot);
          if (!url) return null;
          return (
            <img
              key={shot + idx}
              src={url}
              alt={`${game.title} screenshot ${idx + 1}`}
              className="w-full rounded-lg object-cover border border-white/5 shadow-lg"
              draggable={false}
            />
          );
        })}
      </div>
    </div>
  );
}

/* ---- About tab ---- */

function AboutTab({ game }: { game: Game }) {
  return (
    <div>
      <div className="flex items-center gap-2 mb-4">
        <div className="w-1 h-4 rounded-full" style={{ background: SWITCH_CYAN }} />
        <h3 className="text-sm font-semibold text-zinc-300">About This Game</h3>
      </div>
      {game.description_html ? (
        <RichDescription html={game.description_html} />
      ) : game.description ? (
        <p className="text-zinc-300 leading-relaxed">{game.description}</p>
      ) : (
        <p className="text-zinc-500 italic">No description available.</p>
      )}

      {(game.developers.length > 0 || game.publishers.length > 0) && (
        <div className="mt-8 grid grid-cols-2 gap-4">
          {game.developers.length > 0 && <InfoBlock label="Developer" value={game.developers.join(', ')} />}
          {game.publishers.length > 0 && <InfoBlock label="Publisher" value={game.publishers.join(', ')} />}
          {game.release_year && <InfoBlock label="Release Year" value={String(game.release_year)} />}
          {game.platform && <InfoBlock label="Platform" value={game.platform} />}
        </div>
      )}
    </div>
  );
}

/* ---- Info block ---- */

function InfoBlock({ label, value }: { label: string; value: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5">
      <span className="text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">{label}</span>
      <span className="text-sm text-zinc-100 font-medium">{value}</span>
    </div>
  );
}

/* ================================================================
   OPTIONS MENU (Switch-style + overlay)
   ================================================================ */

function OptionsMenu({
  onClose,
  onDesktop,
  onSearch,
  onSettings,
  onMarketplace,
  onProfile,
  onToggleWindowed,
  windowed,
}: {
  onClose: () => void;
  onDesktop: () => void;
  onSearch: () => void;
  onSettings: () => void;
  onMarketplace: () => void;
  onProfile: () => void;
  onToggleWindowed: () => void;
  windowed: boolean;
}) {
  const items: { icon: ReactNode; label: string; onClick: () => void; danger?: boolean }[] = [
    { icon: <User size={18} />, label: 'Edit Profile', onClick: onProfile },
    { icon: <Search size={18} />, label: 'Search Games', onClick: onSearch },
    { icon: <Store size={18} />, label: 'Marketplace', onClick: onMarketplace },
    { icon: <SettingsIcon size={18} />, label: 'Settings', onClick: onSettings },
    { icon: windowed ? <Maximize2 size={18} /> : <Monitor size={18} />, label: windowed ? 'Fullscreen Mode' : 'Windowed Mode', onClick: onToggleWindowed },
    { icon: <Monitor size={18} />, label: 'Exit to Desktop', onClick: onDesktop },
    {
      icon: <Power size={18} />,
      label: 'Exit XandStation',
      onClick: () => { quitApp().catch((e) => console.error('Failed to quit', e)); },
      danger: true,
    },
  ];

  return (
    <div className="absolute inset-0 bg-black/60 backdrop-blur-sm flex items-start justify-end p-8" onClick={onClose}>
      <motion.div
        initial={{ opacity: 0, x: 20 }}
        animate={{ opacity: 1, x: 0 }}
        exit={{ opacity: 0, x: 20 }}
        transition={{ duration: 0.2 }}
        className="w-72 rounded-2xl overflow-hidden border border-white/10 shadow-2xl"
        style={{ background: '#353535' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-4 pt-4 pb-2">
          <div className="flex items-center gap-2 mb-3">
            <div className="w-1 h-4 rounded-full" style={{ background: SWITCH_CYAN }} />
            <span className="text-xs font-bold tracking-wider text-zinc-400 uppercase">Options</span>
          </div>
        </div>
        <ul className="px-2 pb-2">
          {items.map((it) => (
            <li key={it.label}>
              <button
                onClick={() => { it.onClick(); onClose(); }}
                className={`w-full flex items-center gap-3 px-3 py-3 rounded-lg text-sm font-medium transition-colors ${
                  it.danger ? 'text-red-400 hover:bg-red-500/10' : 'text-zinc-200 hover:bg-white/8'
                }`}
              >
                <span className={it.danger ? 'text-red-400' : 'text-zinc-400'}>{it.icon}</span>
                <span>{it.label}</span>
              </button>
            </li>
          ))}
        </ul>
        <div className="flex items-center justify-between px-4 py-3 border-t border-white/10">
          <SwitchHint glyph="B" label="Close" onClick={onClose} />
          <SwitchConsoleIcon />
        </div>
      </motion.div>
    </div>
  );
}

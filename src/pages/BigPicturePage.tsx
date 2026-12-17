import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { BigPictureCursor } from '../components/bigpicture/BigPictureCursor';
import { ControllerToast } from '../components/bigpicture/ControllerToast';
import {
  Wifi,
  Bell,
  AlertCircle,
  X,
  Search,
  Monitor,
  Maximize2,
  Settings as SettingsIcon,
  Star,
  Gamepad,
  Gamepad2,
  Keyboard,
  Play,
  UserCog,
  Store,
  Zap,
  Cloud,
  CloudOff,
  Power,
} from 'lucide-react';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api } from '../api';
import { useLibraryStore } from '../store';
import { BigPictureCard } from '../components/bigpicture/BigPictureCard';
import { NowPlayingScreen } from '../components/bigpicture/NowPlayingScreen';
import { ReturnToUiDialog } from '../components/bigpicture/ReturnToUiDialog';
import { useController, useGamepad, type ControllerKind } from '../hooks/useController';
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
import { quitApp } from '../lib/quitApp';
import { PlayWithBar } from '../components/controller/InputDevice';
import { hasDisplayableImage } from '../utils/gameImages';

// ---------- Categories ----------

interface Category {
  id: string;
  label: string;
  filter: (game: Game) => boolean;
}

/**
 * Build the chip row from the library: always-on tabs first, then a few
 * popular genres so the UI mirrors the PS5 home (ALL / RACING / RPG …).
 */
function buildCategories(games: Game[]): Category[] {
  const base: Category[] = [
    { id: 'all', label: 'ALL', filter: () => true },
    { id: 'favorites', label: 'FAVORITES', filter: (g) => g.is_favorite },
    { id: 'recent', label: 'RECENT', filter: (g) => !!g.last_played_at },
  ];

  const counts = new Map<string, number>();
  for (const g of games) {
    for (const genre of g.genres) {
      const key = genre.trim();
      if (!key) continue;
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
  }
  const genres: Category[] = Array.from(counts.entries())
    .sort((a, b) => b[1] - a[1])
    .slice(0, 7)
    .map(([genre]) => ({
      id: `genre:${genre}`,
      label: genre.toUpperCase(),
      filter: (g) => g.genres.some((x) => x.toLowerCase() === genre.toLowerCase()),
    }));

  // Archived games live in cold storage and can't be launched until
  // restored, so they're kept out of every other tab (see `visibleGames`)
  // and only surfaced here. Only show the tab at all when there's
  // something archived to browse.
  const hasArchived = games.some((g) => g.storage_status === 'archived');
  const archived: Category[] = hasArchived
    ? [{ id: 'archived', label: 'ARCHIVED', filter: (g) => g.storage_status === 'archived' }]
    : [];

  return [...base, ...genres, ...archived];
}

// ---------- Page ----------

export function BigPicturePage() {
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
    profile,
    showLaunchSplash,
  } = useLibraryStore();

  const [focusedIdx, setFocusedIdx] = useState(0);
  const [categoryIdx, setCategoryIdx] = useState(0);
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

  const containerRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const detailsScrollRef = useRef<HTMLDivElement>(null);

  const gamepad = useGamepad();
  const ds4 = useDs4WindowsStatus(true);
  const vault = useVaultStatus(true);

  // Big Picture soundscape: a quiet ambient loop while the page is
  // mounted, plus a slide SFX trigger we fire on every navigation step
  // (tile focus change + tab cycle).
  const { playSlide } = useBigPictureAudio(!runningGameId);

  // Enter true OS fullscreen while in Big Picture and hide window decorations
  // so there's no title bar / chrome. The hook also handles the "windowed
  // mode" toggle and guarantees the window is restored on unmount.
  useAutoFullscreen({ enabled: !windowed });

  useEffect(() => {
    api.rawSetting
      .get('bg_mode')
      .then((v: string | null) => setBgMode(v === 'screenshots' ? 'screenshots' : 'trailers'))
      .catch(console.error);
  }, []);

  useEffect(() => {
    loadGames();
  }, [loadGames]);

  // Tick the clock once per minute.
  useEffect(() => {
    const t = setInterval(() => setNow(new Date()), 30_000);
    return () => clearInterval(t);
  }, []);

  // Auto-dismiss launch errors after 4 seconds
  useEffect(() => {
    if (!launchError) return;
    const t = setTimeout(() => clearLaunchError(), 4000);
    return () => clearTimeout(t);
  }, [launchError, clearLaunchError]);

  // Listen for the global "return to UI" hotkey (Ctrl+F12 / Select+Start).
  // When fired while a game is running, bring XandStation to the foreground
  // and show the action dialog.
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

  const categories = useMemo(() => buildCategories(games), [games]);
  const activeCategory = categories[Math.min(categoryIdx, categories.length - 1)] ?? categories[0];

  // Filter + sort games by the active category and the search query.
  const visibleGames = useMemo<Game[]>(() => {
    // Archived games only belong on the ARCHIVED tab — hide them everywhere
    // else so the home grid shows only what's actually launchable.
    const base =
      activeCategory.id === 'archived'
        ? games
        : games.filter((g) => g.storage_status !== 'archived');
    // Hide games that have no displayable image.
    const withImage = base.filter(hasDisplayableImage);
    let list = withImage.filter(activeCategory.filter);
    if (searchQuery.trim()) {
      const q = searchQuery.toLowerCase();
      list = list.filter(
        (g) =>
          g.title.toLowerCase().includes(q) ||
          g.genres.some((genre) => genre.toLowerCase().includes(q)) ||
          g.developers.some((d) => d.toLowerCase().includes(q))
      );
    }
    if (activeCategory.id === 'recent') {
      list = [...list].sort((a, b) => {
        const ax = a.last_played_at ? Date.parse(a.last_played_at) : 0;
        const bx = b.last_played_at ? Date.parse(b.last_played_at) : 0;
        return bx - ax;
      });
    } else {
      list = [...list].sort((a, b) => a.title.localeCompare(b.title));
    }
    return list;
  }, [games, activeCategory, searchQuery]);

  // Whenever the visible game list shrinks, clamp the focus.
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

  const cycleCategory = useCallback(
    (delta: number) => {
      if (categories.length === 0) return;
      // Only tick the slide SFX when the wrap actually changes index.
      // (Single-category libraries → no SFX, no false navigation feel.)
      if (categories.length > 1) playSlide();
      setCategoryIdx((i) => {
        const next = (i + delta + categories.length) % categories.length;
        return next;
      });
      setFocusedIdx(0);
    },
    [categories.length, playSlide]
  );

  // Single switchboard for keyboard + gamepad input.
  const handleAction = useCallback(
    (action: string) => {
      // Search overlay swallows nav keys; only Esc/back closes it.
      if (showSearch) {
        if (action === 'back') {
          setShowSearch(false);
          setSearchQuery('');
        }
        return;
      }
      // Modal precedence: details / top menu close on back.
      // Settings modal swallows everything except back/escape.
      if (showSettings) {
        if (action === 'back') setShowSettings(false);
        return;
      }
      if (showMarketplace) {
        if (action === 'back') setShowMarketplace(false);
        return;
      }
      if (showDetails) {
        if (action === 'back' || action === 'details' || action === 'up') setShowDetails(false);
        if (action === 'confirm' && focused) {
          setShowDetails(false);
          launchGame(focused.id);
        }
        // Down scrolls through the details content.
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
            // Only tick when the focus actually moves — avoids the
            // SFX firing when the user is already at the leftmost tile.
            if (next !== i) {
              playSlide();
              scrollToCard(next);
            }
            return next;
          });
          break;
        case 'right':
          setFocusedIdx((i) => {
            const next = Math.min(visibleGames.length - 1, i + 1);
            if (next !== i) {
              playSlide();
              scrollToCard(next);
            }
            return next;
          });
          break;
        case 'down':
          // Down from the tile row dives into the game's details page,
          // mirroring the PS5 "swipe down on a tile" gesture.
          if (focused) setShowDetails(true);
          break;
        case 'up':
          // Up is a no-op on the main screen (already at the top row).
          break;
        case 'prevTab':
          cycleCategory(-1);
          break;
        case 'nextTab':
          cycleCategory(+1);
          break;
        case 'confirm':
          // PS5-style: confirm opens the game's details page; the Play
          // button there actually launches.
          if (focused) setShowDetails(true);
          break;
        case 'back':
          // Without an open overlay, Circle is a no-op (intentional — keeps
          // users from accidentally exiting Big Picture). Use the Top Menu
          // for explicit navigation.
          break;
        case 'details':
          if (focused) setShowDetails(true);
          break;
        case 'topMenu':
          setShowTopMenu(true);
          break;
        case 'options':
          // Share / touchpad → exit Big Picture.
          setAppMode('desktop');
          break;
        case 'start':
          setShowSearch(true);
          setTimeout(() => searchRef.current?.focus(), 50);
          break;
      }
    },
    [
      cycleCategory,
      focused,
      launchGame,
      playSlide,
      scrollToCard,
      setAppMode,
      setSearchQuery,
      showDetails,
      showProfile,
      showSearch,
      showSettings,
      showMarketplace,
      showTopMenu,
      visibleGames.length,
    ]
  );

  // Suppress all input handling while:
  //  - The launch splash is up (accidental press during the 7 s overlay).
  //  - A game is running (NowPlayingScreen has its own useController; if
  //    we kept this one active the user's gamepad/keyboard would navigate
  //    the library behind the now-playing screen and silently launch games).
  useController({ onAction: handleAction, enabled: !showLaunchSplash && !runningGameId });

  // Background priority: in-game screenshot -> hero art -> cover. The
  // user explicitly asked for in-game pictures behind the library, so
  // we run through `gameBackgroundUrl` instead of just hero/cover.
  const heroUrl = focused ? gameBackgroundUrl(focused) : undefined;

  // Cross-fade: keep the previous hero visible so CSS transitions can
  // dissolve it out while the new hero fades in.
  const prevHeroUrlRef = useRef<string | undefined>(undefined);
  const prevHeroUrl = prevHeroUrlRef.current;
  useEffect(() => {
    if (heroUrl) prevHeroUrlRef.current = heroUrl;
  }, [heroUrl]);

  // After 5 s of stable focus on a tile, swap the static hero for the
  // game's trailer or screenshot slideshow based on user preference.
  // Suspended while any modal is open so the media never plays under
  // a search/details overlay where the user can't see it.
  const bgActive = !!(focused && !showDetails && !showSearch && !showTopMenu && !showSettings && !showMarketplace);
  const trailerCandidate = bgActive && bgMode === 'trailers' ? focused?.id : undefined;
  const trailer = useFocusedTrailer(trailerCandidate);

  const ssScreenshots = bgActive && bgMode === 'screenshots' ? focused?.screenshots : undefined;
  const slideshow = useFocusedScreenshots(ssScreenshots, bgActive && bgMode === 'screenshots');

  const bgReady = bgMode === 'trailers' ? trailer.ready : slideshow.ready;

  // While a game is running, take over the entire UI with the Now
  // Playing screen — no library nav, no hero shuffle, just the launched
  // game's wallpaper and a single Stop CTA. Mirrors how PS5 swaps the
  // dash for a "playing" surface.
  const runningGame = useMemo(
    () => (runningGameId ? games.find((g) => g.id === runningGameId) : undefined),
    [runningGameId, games]
  );

  const handleShowReturnDialog = useCallback(() => {
    setShowReturnDialog(true);
  }, []);

  const handleStopGame = useCallback(async () => {
    if (!runningGame) return;
    setStopping(true);
    setShowReturnDialog(false);
    try {
      await stopGame(runningGame.id);
    } catch {
      // game-exited event will clear runningGameId; swallow so UI stays stable
    } finally {
      setStopping(false);
    }
  }, [runningGame, stopGame]);

  const handleMinimizeGame = useCallback(async () => {
    if (!runningGame) return;
    setShowReturnDialog(false);
    try {
      await minimizeGame(runningGame.id);
    } catch {
      // non-fatal — game may have already exited
    }
  }, [runningGame, minimizeGame]);

  const handleCancelReturn = useCallback(() => {
    setShowReturnDialog(false);
  }, []);

  // Clear the dialog when the game exits naturally.
  useEffect(() => {
    if (!runningGameId) setShowReturnDialog(false);
  }, [runningGameId]);

  if (runningGame) {
    return (
      <>
        <NowPlayingScreen
          game={runningGame}
          onShowDialog={handleShowReturnDialog}
          stopping={stopping}
          kind={gamepad.kind}
        />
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

  return (
    <div className="fixed inset-0 text-white flex flex-col overflow-hidden" style={{ background: 'var(--bg-primary)', cursor: 'none' }}>
      {/* ---------- Hero background ----------
          Two layers stacked behind the readability gradients: the
          static hero art, and (when available) the focused game's
          trailer that fades in after a 5-second dwell.  Cross-fading
          between the two keeps the transition cinematic instead of a
          hard cut. */}
      <div className="absolute inset-0">
        {/* Fallback gradient when nothing is loaded yet */}
        <div className="absolute inset-0" style={{ background: 'linear-gradient(135deg, var(--bg-sidebar), var(--bg-primary))' }} />

        {/* Previous hero — fades out behind the incoming one */}
        {prevHeroUrl && prevHeroUrl !== heroUrl && (
          <img
            key={`prev-${prevHeroUrl}`}
            src={prevHeroUrl}
            alt=""
            aria-hidden
            className="absolute inset-0 w-full h-full object-cover transition-opacity duration-700"
            style={{ opacity: 0 }}
            draggable={false}
          />
        )}

        {/* Current hero — fades out when trailer or slideshow is ready */}
        {heroUrl && (
          <img
            key={heroUrl}
            src={heroUrl}
            alt=""
            aria-hidden
            className="absolute inset-0 w-full h-full object-cover transition-opacity duration-700"
            style={{ opacity: bgReady ? 0 : 1 }}
            draggable={false}
          />
        )}

        {/* Trailer layer (when bg mode = trailers) */}
        {trailer.url && (
          <video
            key={trailer.url}
            src={trailer.url}
            autoPlay
            muted
            loop
            playsInline
            className="absolute inset-0 w-full h-full object-cover transition-opacity duration-700"
            style={{ opacity: trailer.ready ? 1 : 0 }}
            aria-hidden
          />
        )}

        {/* Screenshot slideshow layer (when bg mode = screenshots) */}
        {slideshow.ready && (
          <>
            {slideshow.url && (
              <img
                key={slideshow.url}
                src={slideshow.url}
                alt=""
                aria-hidden
                className="absolute inset-0 w-full h-full object-cover transition-opacity duration-1000"
                style={{ opacity: slideshow.showNext ? 0 : 1 }}
                draggable={false}
              />
            )}
            {slideshow.nextUrl && (
              <img
                key={slideshow.nextUrl}
                src={slideshow.nextUrl}
                alt=""
                aria-hidden
                className="absolute inset-0 w-full h-full object-cover transition-opacity duration-1000"
                style={{ opacity: slideshow.showNext ? 1 : 0 }}
                draggable={false}
              />
            )}
          </>
        )}

        {/* Vignette / readability overlays */}
        <div className="absolute inset-0 bg-black/20" />
        <div className="absolute inset-0 bg-gradient-to-t from-black/90 via-black/30 to-transparent" />
        <div className="absolute inset-0 bg-gradient-to-r from-black/40 via-transparent to-black/20" />
      </div>

      {/* ---------- Launch error toast ---------- */}
      {launchError && (
        <div className="absolute top-4 left-1/2 -translate-x-1/2 z-50 flex items-center gap-3 bg-red-900/90 border border-red-700 text-red-100 rounded-2xl px-5 py-3 shadow-2xl backdrop-blur-sm max-w-lg">
          <AlertCircle size={18} className="shrink-0" />
          <span className="text-sm">{launchError}</span>
          <button onClick={clearLaunchError} className="ml-2 text-red-300 hover:text-white">
            <X size={16} />
          </button>
        </div>
      )}

      {/* ---------- Top bar ---------- */}
      <header className="relative z-10 flex items-center justify-between px-12 pt-8 shrink-0">
        {/* Left: brand wordmark + time + wifi.
            The XANDSTATION lettering keeps the same Noto display font as
            the splash so the brand carries through into the live UI. */}
        <div className="flex items-center gap-6">
          <span
            className="font-display-sans tracking-[0.4em] select-none"
            style={{ fontSize: 'var(--bp-title-font-size)', color: 'var(--bp-title-color)' }}
            aria-label="Xandstation"
          >
            XANDSTATION
          </span>
          <div className="h-5 w-px bg-white/15" aria-hidden />
          <div className="flex items-center gap-3 text-zinc-200">
            <div className="flex flex-col items-end">
              <span className="text-base font-medium tabular-nums leading-tight">{formatTime(now)}</span>
              <span className="text-[11px] text-zinc-400 leading-tight">{formatDate(now)}</span>
            </div>
            <Wifi size={16} className="text-zinc-300" />
          </div>
        </div>

        {/* Right: notifications, library count, controller status, avatar */}
        <div className="flex items-center gap-5 text-zinc-200">
          <div className="flex items-center gap-1.5">
            <Bell size={16} className="text-zinc-300" />
            <span className="text-xs tabular-nums text-zinc-300">
              {runningGameId ? 1 : 0}
            </span>
          </div>
          <div
            className="flex items-center gap-1.5"
            title={`${games.length} game${games.length === 1 ? '' : 's'} in your library`}
          >
            <Gamepad size={16} className="text-zinc-300" />
            <span className="text-xs tabular-nums text-zinc-300">{games.length}</span>
          </div>
          <div
            title={
              gamepad.connected
                ? `${gamepadKindLabel(gamepad.kind)} controller connected`
                : 'Keyboard input — plug in a controller for console-style prompts'
            }
            className={[
              'flex items-center gap-1.5',
              gamepad.connected ? 'text-emerald-300' : 'text-zinc-400',
            ].join(' ')}
          >
            {gamepad.connected ? <Gamepad2 size={16} /> : <Keyboard size={16} />}
          </div>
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
              <Zap size={16} className={ds4.running ? 'fill-current' : ''} />
              <span className="text-[11px] font-semibold uppercase tracking-wide">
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
              {vault.online ? <Cloud size={16} /> : <CloudOff size={16} />}
              <span className="text-[11px] font-semibold uppercase tracking-wide">
                Vault {vault.online ? 'Online' : 'Offline'}
              </span>
            </div>
          )}
          <ProfileButton
            profile={profile}
            onClick={() => setShowTopMenu((s) => !s)}
          />
        </div>
      </header>

      {/* ---------- Category chip row (just under the top bar) ---------- */}
      <div className="relative z-10 px-12 pt-6 shrink-0">
        <CategoryChips
          categories={categories}
          activeIndex={categoryIdx}
          onSelect={(idx) => {
            if (idx !== categoryIdx) playSlide();
            setCategoryIdx(idx);
            setFocusedIdx(0);
          }}
          kind={gamepad.kind}
        />
      </div>

      {/* Spacer pushes the tile row to the bottom, like the PS5 home screen. */}
      <div className="flex-1 min-h-0" />

      {/* ---------- Tile row ---------- */}
      <section className="relative z-10 pb-8 shrink-0">
        <div
          ref={containerRef}
          className="flex items-end gap-5 overflow-x-auto px-12 pb-6 pt-16 scroll-smooth"
          style={{ scrollbarWidth: 'none' }}
        >
          {visibleGames.length === 0 ? (
            <div className="flex-1 flex flex-col items-center justify-center gap-3 text-zinc-400 py-12">
              <p className="text-2xl font-semibold">No games in this category</p>
              <p className="text-sm text-zinc-500">
                Press <kbd className="px-1.5 py-0.5 rounded bg-zinc-800 border border-zinc-700 text-xs">L1</kbd>
                {' / '}
                <kbd className="px-1.5 py-0.5 rounded bg-zinc-800 border border-zinc-700 text-xs">R1</kbd>
                {' '}to switch tabs, or open the Top Menu to add games.
              </p>
            </div>
          ) : (
            visibleGames.map((game, idx) => (
              <div
                key={game.id}
                // Wider tiles so the 16:9 BigPictureCard reads well at TV
                // viewing distances and Steam's wide capsule artwork
                // covers the tile instead of being lost in blur padding.
                className="shrink-0 w-72 cursor-pointer"
                onClick={() => {
                  if (idx === focusedIdx) {
                    // Mirror the gamepad confirm binding: open details first,
                    // never launch the game directly from a tile click.
                    setShowDetails(true);
                  } else {
                    playSlide();
                    setFocusedIdx(idx);
                    scrollToCard(idx);
                  }
                }}
              >
                <BigPictureCard
                  game={game}
                  focused={idx === focusedIdx}
                  running={runningGameId === game.id}
                />
              </div>
            ))
          )}
        </div>

        {/* Platform / focused-game tagline (below the row, like the "PS5" pill) */}
        <div className="px-12 flex items-end justify-between gap-6">
          <div className="min-w-0">
            {focused && (
              <>
                <div className="text-[10px] font-bold tracking-[0.25em] text-zinc-400 uppercase">
                  {focused.platform || 'Library'}
                </div>
                <h2 className="text-xl font-semibold text-white truncate max-w-2xl mt-0.5">
                  {focused.title}
                </h2>
                <div className="flex items-center gap-3 mt-1 text-zinc-400 text-xs">
                  {focused.play_time_seconds > 0 && (
                    <span>{formatPlayTime(focused.play_time_seconds)} played</span>
                  )}
                  <span>{formatLastPlayed(focused.last_played_at)}</span>
                  {isLaunching && <Spinner size={14} className="text-zinc-300" />}
                </div>
              </>
            )}
          </div>

          {/* Bottom-right control hints — match the PS5 mock */}
          <div className="flex items-center gap-6 pb-1 shrink-0">
            <button onClick={() => setAppMode('desktop')} className="text-zinc-400 hover:text-zinc-100 transition-colors">
              <ControlHint kind={gamepad.kind} button="options" label="Desktop" />
            </button>
            <button onClick={() => setShowTopMenu(true)} className="text-zinc-400 hover:text-zinc-100 transition-colors">
              <ControlHint kind={gamepad.kind} button="triangle" label="Top Menu" />
            </button>
            <button onClick={() => focused && setShowDetails(true)} className="text-zinc-400 hover:text-zinc-100 transition-colors">
              <ControlHint kind={gamepad.kind} button="cross" label="Details" />
            </button>
          </div>
        </div>
      </section>

      {/* ---------- Search overlay ---------- */}
      {showSearch && (
        <div className="absolute inset-0 z-40 bg-black/70 backdrop-blur-sm flex items-start justify-center pt-32">
          <div className="flex items-center gap-3 bg-zinc-900/90 backdrop-blur rounded-2xl px-5 py-3 border border-zinc-700 w-[28rem] shadow-2xl">
            <Search size={18} className="text-zinc-400" />
            <input
              ref={searchRef}
              className="bg-transparent text-white text-lg outline-none flex-1 placeholder-zinc-500"
              placeholder="Search games…"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Escape' || e.key === 'Enter') {
                  setShowSearch(false);
                  if (e.key === 'Escape') setSearchQuery('');
                }
              }}
              autoFocus
            />
            <button
              onClick={() => { setShowSearch(false); setSearchQuery(''); }}
              className="text-zinc-400 hover:text-white"
            >
              <X size={18} />
            </button>
          </div>
        </div>
      )}

      {/* ---------- Details overlay ---------- */}
      <AnimatePresence>
        {showDetails && focused && (
          <motion.div
            key="details-overlay"
            initial={{ opacity: 0, scale: 0.97, y: 8 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.97, y: 8 }}
            transition={{ type: 'spring', stiffness: 380, damping: 30 }}
            className="absolute inset-0 z-50"
          >
            <DetailsOverlay
              game={focused}
              isLaunching={isLaunching}
              running={runningGameId === focused.id}
              scrollRef={detailsScrollRef}
              onClose={() => setShowDetails(false)}
              onLaunch={() => {
                setShowDetails(false);
                launchGame(focused.id);
              }}
              onToggleFavorite={() => toggleFavorite(focused.id)}
              onStorageChanged={() => loadGames()}
              kind={gamepad.kind}
            />
          </motion.div>
        )}
      </AnimatePresence>

      {/* ---------- Top menu overlay ---------- */}
      <AnimatePresence>
        {showTopMenu && (
          <motion.div
            key="top-menu-overlay"
            initial={{ opacity: 0, scale: 0.97, y: 8 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.97, y: 8 }}
            transition={{ type: 'spring', stiffness: 380, damping: 30 }}
            className="absolute inset-0 z-50"
          >
            <TopMenuOverlay
              onClose={() => setShowTopMenu(false)}
              onDesktop={() => setAppMode('desktop')}
              onSearch={() => {
                setShowTopMenu(false);
                setShowSearch(true);
                setTimeout(() => searchRef.current?.focus(), 50);
              }}
              onSettings={() => {
                setShowTopMenu(false);
                setShowSettings(true);
              }}
              onMarketplace={() => {
                setShowTopMenu(false);
                setShowMarketplace(true);
              }}
              onProfile={() => {
                setShowTopMenu(false);
                setShowProfile(true);
              }}
              onToggleWindowed={() => {
                setShowTopMenu(false);
                setWindowed((w) => !w);
              }}
              windowed={windowed}
              kind={gamepad.kind}
            />
          </motion.div>
        )}
      </AnimatePresence>

      {/* ---------- Settings + Profile modals ---------- */}
      <SettingsModal open={showSettings} onClose={() => {
        setShowSettings(false);
        api.rawSetting
          .get('bg_mode')
          .then((v: string | null) => setBgMode(v === 'screenshots' ? 'screenshots' : 'trailers'))
          .catch(console.error);
      }} />
      <ProfileModal open={showProfile} onClose={() => setShowProfile(false)} />
      <BigPictureMarketplace open={showMarketplace} onClose={() => setShowMarketplace(false)} />

      {/* Custom cursor — hides the OS pointer and replaces it with our own.
          Right stick drives the cursor; R3 (stick press) fires a click. */}
      <BigPictureCursor />

      {/* PS5-style toast when a controller is plugged in or removed */}
      <ControllerToast />
    </div>
  );
}

/**
 * Top-bar avatar button. Shows the user's uploaded picture if set,
 * otherwise the first letter of their display name (or "X"). Clicking
 * it opens the Big Picture top menu so the user can edit their profile,
 * change settings, or exit to desktop.
 */
function ProfileButton({
  profile,
  onClick,
}: {
  profile: { name?: string; avatar_path?: string } | undefined;
  onClick: () => void;
}) {
  const hasAvatar = Boolean(profile?.avatar_path);
  const avatarSrc = profile?.avatar_path
    ? assetUrl(profile.avatar_path)
    : undefined;
  const initial = (profile?.name?.trim()?.[0] ?? 'X').toUpperCase();
  const label = profile?.name?.trim() || 'Open menu';

  return (
    <button
      type="button"
      onClick={onClick}
      title={label}
      aria-label={`${label} — open menu`}
      className="group flex items-center gap-2 focus:outline-none"
    >
      {profile?.name && (
        <span className="hidden md:inline text-sm font-medium text-zinc-100 tracking-tight max-w-[10rem] truncate">
          {profile.name}
        </span>
      )}
      <span
        className={[
          'relative w-8 h-8 rounded-full overflow-hidden flex items-center justify-center shadow-md',
          'border border-white/10 transition-all duration-150',
          'group-hover:ring-2 group-hover:ring-white/40 group-hover:scale-[1.05]',
          hasAvatar
            ? 'bg-zinc-900'
            : 'bg-gradient-to-br from-amber-400 to-amber-600 text-amber-950 text-[12px] font-bold',
        ].join(' ')}
      >
        {hasAvatar && avatarSrc ? (
          <img
            src={avatarSrc}
            alt=""
            aria-hidden
            className="w-full h-full object-cover"
            draggable={false}
          />
        ) : (
          initial
        )}
      </span>
    </button>
  );
}

// ---------- Sub-components ----------

function CategoryChips({
  categories,
  activeIndex,
  onSelect,
  kind,
}: {
  categories: Category[];
  activeIndex: number;
  onSelect: (idx: number) => void;
  kind: ControllerKind;
}) {
  return (
    <div className="flex items-center gap-3">
      <ShoulderGlyph kind={kind} side="left" />
      <div className="flex items-center gap-1 overflow-x-auto" style={{ scrollbarWidth: 'none' }}>
        {categories.map((cat, idx) => {
          const active = idx === activeIndex;
          return (
            <button
              key={cat.id}
              onClick={() => onSelect(idx)}
              className="relative shrink-0 px-4 py-1.5 rounded-full font-bold tracking-wider uppercase transition-colors"
              style={{
                fontSize: 'var(--chip-font-size)',
                color: active ? 'var(--chip-active-color)' : 'var(--chip-inactive-color)',
              }}
            >
              {active && (
                <motion.div
                  layoutId="chip-indicator"
                  className="absolute inset-0 rounded-full"
                  style={{
                    background: `hsl(var(--accent-h) var(--accent-s) 45%)`,
                    boxShadow: `0 0 12px hsl(var(--accent-h) var(--accent-s) 45% / 0.55)`,
                  }}
                  transition={{ type: 'spring', stiffness: 400, damping: 30 }}
                />
              )}
              <span className="relative z-10">
                {cat.label}
              </span>
            </button>
          );
        })}
      </div>
      <ShoulderGlyph kind={kind} side="right" />
    </div>
  );
}

/**
 * L1 / R1 (or LB / RB / Shift+Tab / Tab) shoulder pill rendered alongside
 * the category strip. Adapts to whatever input device the user is on.
 */
function ShoulderGlyph({ kind, side }: { kind: ControllerKind; side: 'left' | 'right' }) {
  let label: string;
  if (kind === 'keyboard') {
    label = side === 'left' ? 'Shift+Tab' : 'Tab';
  } else if (kind === 'xbox') {
    label = side === 'left' ? 'LB' : 'RB';
  } else {
    label = side === 'left' ? 'L1' : 'R1';
  }
  return (
    <span className="shrink-0 px-2.5 py-0.5 rounded-full bg-zinc-800/80 border border-zinc-600/60 text-[11px] font-semibold text-zinc-200 tracking-wide">
      {label}
    </span>
  );
}

/**
 * Single chunk in the bottom-right control hint legend.
 */
function ControlHint({
  kind,
  button,
  label,
}: {
  kind: ControllerKind;
  button: 'cross' | 'circle' | 'triangle' | 'square' | 'options';
  label: string;
}) {
  return (
    <div className="flex items-center gap-2 text-[11px] text-zinc-300 font-medium tracking-wide">
      <ButtonGlyph kind={kind} button={button} />
      <span className="uppercase">{label}</span>
    </div>
  );
}

/**
 * A small button glyph. Renders PlayStation glyphs for DS4/DS5/generic
 * pads, Xbox letters for XInput pads, and named keyboard keys when no
 * controller is connected. Keeps the on-screen prompt matched to
 * whatever the user is actually pressing.
 */
function ButtonGlyph({
  kind,
  button,
}: {
  kind: ControllerKind;
  button: 'cross' | 'circle' | 'triangle' | 'square' | 'options';
}) {
  // ---------- Keyboard mode ---------- //
  // Render each prompt as a labeled key cap. Cross → Enter, Circle → Esc,
  // etc. — these mirror the bindings declared in `useController`.
  if (kind === 'keyboard') {
    const labels: Record<typeof button, string> = {
      cross: 'Enter',
      circle: 'Esc',
      square: 'I',
      triangle: 'T',
      options: 'F10',
    };
    return <KeyCap label={labels[button]} wide={button !== 'square' && button !== 'triangle'} />;
  }

  // ---------- Gamepad mode ---------- //
  if (button === 'options') {
    // Show as a pill — Options on DS4/DS5, Menu on Xbox.
    return (
      <span className="px-2 py-0.5 rounded-full bg-zinc-700/70 border border-zinc-500/40 text-[10px] font-semibold tracking-wider text-zinc-100">
        OPTIONS
      </span>
    );
  }

  const isXbox = kind === 'xbox';
  let glyph = '';
  let color = 'text-zinc-100';
  switch (button) {
    case 'cross':
      glyph = isXbox ? 'A' : '✕';
      color = isXbox ? 'text-green-300' : 'text-zinc-100';
      break;
    case 'circle':
      glyph = isXbox ? 'B' : '◯';
      color = isXbox ? 'text-red-300' : 'text-zinc-100';
      break;
    case 'square':
      glyph = isXbox ? 'X' : '◻';
      color = isXbox ? 'text-blue-300' : 'text-zinc-100';
      break;
    case 'triangle':
      glyph = isXbox ? 'Y' : '△';
      color = isXbox ? 'text-yellow-300' : 'text-zinc-100';
      break;
  }
  return (
    <span
      className={`w-6 h-6 rounded-full bg-zinc-800/80 border border-zinc-500/50 flex items-center justify-center text-[12px] font-semibold ${color}`}
    >
      {glyph}
    </span>
  );
}

/**
 * Tiny rounded-rectangle "keycap" used by `ButtonGlyph` when no
 * controller is connected. `wide` lets multi-character labels like
 * "Enter" or "Esc" sit comfortably without squishing the text.
 */
function KeyCap({ label, wide = false }: { label: string; wide?: boolean }) {
  return (
    <span
      className={[
        'inline-flex items-center justify-center h-6 rounded-md',
        'bg-zinc-800/90 border border-zinc-500/60 text-[10px] font-semibold tracking-wide text-zinc-100',
        'shadow-[0_1px_0_rgba(255,255,255,0.05)_inset,0_2px_0_rgba(0,0,0,0.6)]',
        wide ? 'px-2 min-w-[2.25rem]' : 'w-6',
      ].join(' ')}
    >
      {label}
    </span>
  );
}

// ---------- Overlays ----------

function DetailsOverlay({
  game,
  isLaunching,
  running,
  scrollRef,
  onClose,
  onLaunch,
  onToggleFavorite,
  onStorageChanged,
  kind,
}: {
  game: Game;
  isLaunching: boolean;
  running: boolean;
  scrollRef: React.RefObject<HTMLDivElement | null>;
  onClose: () => void;
  onLaunch: () => void;
  onToggleFavorite: () => void;
  onStorageChanged?: () => void;
  kind: ControllerKind;
}) {
  // The overlay scrolls vertically: hero up top, action bar in the middle,
  // rich description below. Mirrors the PS5 game tile detail view layout.
  // Background prefers in-game screenshots; the floating cover prefers the
  // dedicated box art and falls back gracefully so it's never empty.
  const heroSrc = gameBackgroundUrl(game);
  const coverSrc = gameThumbnailUrl(game);
  const screenshots = (game.screenshots ?? []).filter(Boolean);
  return (
    <div ref={scrollRef} className="absolute inset-0 bg-black/95 overflow-y-auto">
      {/* ---------- Hero ---------- */}
      <div className="relative w-full h-[55vh] min-h-[360px] overflow-hidden">
        {heroSrc ? (
          <img
            src={heroSrc}
            alt=""
            aria-hidden
            className="absolute inset-0 w-full h-full object-cover"
            draggable={false}
          />
        ) : (
          <div className="absolute inset-0 bg-gradient-to-br from-violet-900/40 via-zinc-900 to-black" />
        )}
        <div className="absolute inset-0 bg-black/30" />
        <div className="absolute inset-0 bg-gradient-to-t from-black via-black/70 to-transparent" />
        <div className="absolute inset-0 bg-gradient-to-r from-black/80 via-transparent to-transparent" />

        {/* Top-right: close hint */}
        <button
          onClick={onClose}
          className="absolute top-6 right-6 flex items-center gap-2 bg-black/40 hover:bg-black/60 backdrop-blur-sm text-zinc-200 px-4 py-2 rounded-full border border-white/10 text-sm"
        >
          <X size={14} /> Close
        </button>
      </div>

      {/* ---------- Action bar ----------
          Layout matches the PS5 game-tile detail: the cover floats up
          over the hero edge on the left, the title block sits *right of
          the cover* (not stacked on top, which previously clipped it),
          stats row underneath, and the Play/Favorite buttons hug the
          right edge. Each column self-aligns: the title column anchors
          at the top so the small "PC" platform label is never clipped
          by the hero, while the buttons hug the bottom of the row to
          stay aligned with the cover's lower edge. */}
      <div className="px-12 pt-6 pb-6 grid grid-cols-[auto_1fr_auto] items-start gap-8">
        {/* Cover — floats up over the hero edge. Falls back to hero or a
            screenshot when the dedicated box art isn't available so the
            slot is never empty. */}
        {coverSrc ? (
          <img
            src={coverSrc}
            alt={game.title}
            className="w-80 aspect-[16/9] -mt-24 rounded-2xl object-cover border border-white/10 shadow-2xl"
          />
        ) : (
          <div className="w-80 aspect-[16/9] -mt-24 rounded-2xl bg-gradient-to-br from-zinc-700 to-zinc-900 flex items-center justify-center shadow-2xl">
            <span className="text-6xl font-extrabold text-zinc-500">
              {game.title.charAt(0).toUpperCase()}
            </span>
          </div>
        )}

        {/* Title + stats stacked vertically next to the cover */}
        <div className="min-w-0 pb-2 flex flex-col gap-5">
          <div className="min-w-0">
            <div className="text-[10px] font-bold tracking-[0.3em] text-zinc-300 uppercase mb-2">
              {game.platform || 'Library'}
            </div>
            <h2 className="text-4xl xl:text-5xl font-bold text-white leading-tight truncate">
              {game.title}
            </h2>
            {(game.developers.length > 0 || game.release_year) && (
              <p className="text-sm text-zinc-300 mt-2 truncate">
                {game.developers.join(', ')}
                {game.developers.length > 0 && game.release_year ? ' · ' : ''}
                {game.release_year ?? ''}
              </p>
            )}
          </div>

          <div className="grid grid-cols-2 md:grid-cols-4 gap-4">
            <DetailStat label="Play Time" value={formatPlayTime(game.play_time_seconds)} />
            <DetailStat label="Last Played" value={formatLastPlayed(game.last_played_at)} />
            {game.release_year && (
              <DetailStat label="Released" value={String(game.release_year)} />
            )}
            {game.publishers.length > 0 && (
              <DetailStat label="Publisher" value={game.publishers.join(', ')} />
            )}
            {game.is_favorite && (
              <DetailStat
                label="Status"
                value={
                  <span className="inline-flex items-center gap-1 text-yellow-300">
                    <Star size={12} fill="currentColor" /> Favorite
                  </span>
                }
              />
            )}
            {running && (
              <DetailStat
                label="Status"
                value={
                  <span className="inline-flex items-center gap-1 text-emerald-300">
                    <span className="w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse" />
                    Running
                  </span>
                }
              />
            )}
          </div>
        </div>

        {/* Buttons — self-end so they hug the row bottom even though the
            grid is now `items-start`, keeping the Play/Favorite cluster
            visually aligned with the cover's lower edge. */}
        <div className="flex flex-col gap-3 self-end pb-2 w-[25rem] max-w-full">
          {/* Pick the controller before pressing Play */}
          <PlayWithBar gameId={game.id} tone="bigpicture" />
          <div className="flex items-center gap-3">
          <button
            onClick={onLaunch}
            disabled={isLaunching || running}
            className="inline-flex items-center gap-3 bg-white text-zinc-900 px-7 py-3 rounded-xl font-bold text-base hover:bg-zinc-200 transition-colors disabled:opacity-60 shadow-lg"
          >
            {isLaunching ? (
              <Spinner size={18} />
            ) : (
              <Play size={18} fill="currentColor" />
            )}
            {running ? 'Running' : isLaunching ? 'Launching…' : 'Play'}
          </button>
          <button
            onClick={onToggleFavorite}
            className="inline-flex items-center gap-2 bg-zinc-800/80 hover:bg-zinc-700 text-white px-5 py-3 rounded-xl font-medium text-sm border border-zinc-600/50"
          >
            <Star size={16} fill={game.is_favorite ? 'currentColor' : 'none'} />
            {game.is_favorite ? 'Unfavorite' : 'Favorite'}
          </button>
          </div>
        </div>
      </div>

      {/* ---------- Genres ---------- */}
      {game.genres.length > 0 && (
        <div className="px-12 flex flex-wrap gap-2 pb-6">
          {game.genres.map((g) => (
            <span
              key={g}
              className="text-xs px-3 py-1 rounded-full bg-zinc-800/80 border border-zinc-600/40 text-zinc-300"
            >
              {g}
            </span>
          ))}
        </div>
      )}

      {/* ---------- Cold storage (XandVault) ---------- */}
      <div className="px-12 pb-8 max-w-xl">
        <GameStorageSection game={game} onChanged={onStorageChanged} />
      </div>

      {/* ---------- Screenshots strip ---------- */}
      {screenshots.length > 0 && (
        <div className="px-12 pb-10">
          <h3 className="text-sm font-semibold text-zinc-400 tracking-[0.3em] uppercase mb-4 border-b border-white/10 pb-2">
            Screenshots
          </h3>
          <div
            className="flex gap-3 overflow-x-auto pb-2"
            style={{ scrollbarWidth: 'none' }}
          >
            {screenshots.map((shot, idx) => {
              const url = assetUrl(shot);
              if (!url) return null;
              return (
                <img
                  key={shot + idx}
                  src={url}
                  alt={`${game.title} screenshot ${idx + 1}`}
                  className="h-44 w-auto rounded-lg shrink-0 object-cover border border-white/5 shadow-lg"
                  draggable={false}
                />
              );
            })}
          </div>
        </div>
      )}

      {/* ---------- Description ---------- */}
      <div className="px-12 pb-16 max-w-5xl">
        <h3 className="text-sm font-semibold text-zinc-400 tracking-[0.3em] uppercase mb-4 border-b border-white/10 pb-2">
          About This Game
        </h3>
        {game.description_html ? (
          <RichDescription html={game.description_html} />
        ) : game.description ? (
          <p className="text-zinc-300 leading-relaxed">{game.description}</p>
        ) : (
          <p className="text-zinc-500 italic">
            No description has been pulled yet. Open the desktop view to identify this game from
            a metadata provider.
          </p>
        )}
      </div>

      {/* ---------- Bottom-right control hint legend ---------- */}
      <div className="sticky bottom-0 left-0 right-0 flex items-center justify-end gap-5 px-12 py-4 bg-gradient-to-t from-black via-black/90 to-transparent">
        <ScrollDownHint kind={kind} />
        <button onClick={onToggleFavorite} className="hover:text-zinc-100 text-zinc-400 transition-colors">
          <ControlHint kind={kind} button="square" label="Favorite" />
        </button>
        <button onClick={onClose} className="hover:text-zinc-100 text-zinc-400 transition-colors">
          <ControlHint kind={kind} button="circle" label="Back" />
        </button>
        <button
          onClick={onLaunch}
          disabled={isLaunching || running}
          className="hover:text-zinc-100 text-zinc-400 transition-colors disabled:opacity-50"
        >
          <ControlHint kind={kind} button="cross" label="Play" />
        </button>
      </div>
    </div>
  );
}

/**
 * Shows ↑ Back and ↓ Scroll hints in the details overlay footer.
 * Up closes the overlay; down scrolls through the content.
 */
function ScrollDownHint({ kind }: { kind: ControllerKind }) {
  const upGlyph =
    kind === 'keyboard' ? (
      <KeyCap label="↑" />
    ) : (
      <span className="w-6 h-6 rounded-full bg-zinc-800/80 border border-zinc-500/50 flex items-center justify-center text-[11px] font-semibold text-zinc-100">
        ↑
      </span>
    );
  const downGlyph =
    kind === 'keyboard' ? (
      <KeyCap label="↓" />
    ) : (
      <span className="w-6 h-6 rounded-full bg-zinc-800/80 border border-zinc-500/50 flex items-center justify-center text-[11px] font-semibold text-zinc-100">
        ↓
      </span>
    );
  return (
    <>
      <div className="flex items-center gap-1.5 text-[11px] text-zinc-300 font-medium tracking-wide">
        {upGlyph}
        <span className="uppercase">Back</span>
      </div>
      <div className="flex items-center gap-1.5 text-[11px] text-zinc-300 font-medium tracking-wide">
        {downGlyph}
        <span className="uppercase">Scroll</span>
      </div>
    </>
  );
}

/** Compact stat block used in the details overlay action row. */
function DetailStat({
  label,
  value,
}: {
  label: string;
  value: React.ReactNode;
}) {
  return (
    <div className="flex flex-col gap-0.5">
      <span className="text-[10px] font-semibold tracking-[0.2em] text-zinc-500 uppercase">
        {label}
      </span>
      <span className="text-sm text-zinc-100 font-medium truncate">{value}</span>
    </div>
  );
}

function TopMenuOverlay({
  onClose,
  onDesktop,
  onSearch,
  onSettings,
  onMarketplace,
  onProfile,
  onToggleWindowed,
  windowed,
  kind,
}: {
  onClose: () => void;
  onDesktop: () => void;
  onSearch: () => void;
  onSettings: () => void;
  onMarketplace: () => void;
  onProfile: () => void;
  onToggleWindowed: () => void;
  windowed: boolean;
  kind: ControllerKind;
}) {
  const items: { icon: ReactNode; label: string; onClick: () => void; danger?: boolean }[] = [
    { icon: <UserCog size={18} />, label: 'Edit profile', onClick: onProfile },
    { icon: <Search size={18} />, label: 'Search games', onClick: onSearch },
    { icon: <Store size={18} />, label: 'Marketplace', onClick: onMarketplace },
    { icon: <SettingsIcon size={18} />, label: 'Settings', onClick: onSettings },
    {
      icon: <Maximize2 size={18} />,
      label: windowed ? 'Switch to Fullscreen' : 'Switch to Windowed',
      onClick: onToggleWindowed,
    },
    { icon: <Monitor size={18} />, label: 'Exit to Desktop Mode', onClick: onDesktop },
    {
      icon: <Power size={18} />,
      label: 'Exit XandStation',
      onClick: () => { quitApp().catch((e) => console.error('Failed to quit', e)); },
      danger: true,
    },
  ];

  return (
    <div className="absolute inset-0 bg-black/70 backdrop-blur-md flex items-start justify-end p-12">
      <div className="w-80 bg-zinc-950/90 border border-white/10 rounded-3xl shadow-2xl p-4">
        <div className="text-[10px] font-bold tracking-[0.25em] text-zinc-400 uppercase px-3 pt-1 pb-2">
          Top Menu
        </div>
        <ul>
          {items.map((it) => (
            <li key={it.label}>
              <button
                onClick={() => {
                  it.onClick();
                  onClose();
                }}
                className={`w-full flex items-center gap-3 px-3 py-3 rounded-xl text-sm font-medium ${
                  it.danger
                    ? 'text-red-400 hover:bg-red-500/10'
                    : 'text-zinc-200 hover:bg-white/5'
                }`}
              >
                <span className={it.danger ? 'text-red-400' : 'text-zinc-400'}>{it.icon}</span>
                <span>{it.label}</span>
              </button>
            </li>
          ))}
        </ul>
        <div className="flex items-center gap-5 mt-2 pt-3 px-3 border-t border-white/5">
          <button
            onClick={onClose}
            className="flex items-center gap-2 text-zinc-400 hover:text-zinc-100 transition-colors"
          >
            <ControlHint kind={kind} button="circle" label="Close" />
          </button>
        </div>
      </div>
    </div>
  );
}

// ---------- Helpers ----------

function formatTime(d: Date): string {
  const hh = d.getHours().toString().padStart(2, '0');
  const mm = d.getMinutes().toString().padStart(2, '0');
  return `${hh}:${mm}`;
}

function formatDate(d: Date): string {
  return d.toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' });
}

function gamepadKindLabel(k: ControllerKind): string {
  switch (k) {
    case 'playstation': return 'PlayStation';
    case 'xbox': return 'Xbox';
    case 'keyboard': return 'Keyboard';
  }
}

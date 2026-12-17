import { create } from 'zustand';
import { listen } from '@tauri-apps/api/event';
import type {
  AppMode,
  CreateEngineProfileRequest,
  CreateUserProfileRequest,
  EngineProfile,
  Game,
  LaunchScript,
  SortField,
  UpdateProfileRequest,
  UserProfile,
  UserProfileEntry,
  ViewMode,
} from '../types';
import { api } from '../api';
import { useInputStore } from './input';
import { hasDisplayableImage } from '../utils/gameImages';

interface GameExitedPayload {
  game_id: string;
  history_id: string;
  play_time_seconds: number;
  exit_code: number | null;
  error_message: string | null;
  success: boolean;
}

interface LibraryState {
  games: Game[];
  selectedGameId: string | null;
  searchQuery: string;
  sortField: SortField;
  sortAsc: boolean;
  viewMode: ViewMode;
  appMode: AppMode;
  isLaunching: boolean;
  launchError: string | null;
  runningGameId: string | null;
  /**
   * True for ~7 seconds after the user clicks Play. While true, App.tsx
   * shows the animated XANDSTATION logo over everything else and forces
   * the window to alwaysOnTop, hiding the brief windowed flash that many
   * games show before they go fullscreen.
   */
  showLaunchSplash: boolean;

  /** User profile (display name + avatar). `undefined` until loaded. */
  profile: UserProfile | undefined;

  engineProfiles: EngineProfile[];
  activeEngineProfileId: string | null;
  userProfiles: UserProfileEntry[];
  activeUserProfileId: string | null;
  profileReady: boolean;

  // Actions
  loadGames: () => Promise<void>;
  loadProfile: () => Promise<void>;
  updateProfile: (req: UpdateProfileRequest) => Promise<UserProfile>;
  initEvents: () => Promise<() => void>;
  selectGame: (id: string | null) => void;
  setSearchQuery: (q: string) => void;
  setSortField: (field: SortField) => void;
  toggleSortDirection: () => void;
  setViewMode: (mode: ViewMode) => void;
  setAppMode: (mode: AppMode) => void;
  /** Play. Opens the "Play with…" modal first unless `confirmed` or the user turned it off. */
  launchGame: (gameId: string, opts?: { confirmed?: boolean }) => Promise<void>;
  stopGame: (gameId: string) => Promise<void>;
  minimizeGame: (gameId: string) => Promise<void>;
  clearLaunchError: () => void;
  loadEngineProfiles: () => Promise<void>;
  selectEngineProfile: (id: string) => Promise<void>;
  createEngineProfile: (request: CreateEngineProfileRequest) => Promise<EngineProfile>;
  deleteEngineProfile: (id: string) => Promise<void>;
  selectUserProfile: (id: string) => Promise<void>;
  createUserProfile: (request: CreateUserProfileRequest) => Promise<UserProfileEntry>;
  deleteUserProfile: (id: string) => Promise<void>;
  toggleFavorite: (gameId: string) => Promise<void>;
  deleteGame: (gameId: string) => Promise<void>;

  // Derived helpers
  filteredGames: () => Game[];
  selectedGame: () => Game | undefined;
}

export const useLibraryStore = create<LibraryState>((set, get) => ({
  games: [],
  selectedGameId: null,
  searchQuery: '',
  sortField: 'title',
  sortAsc: true,
  viewMode: 'grid',
  // Default to the console-style fullscreen experience — XandStation is a
  // launcher, so it should auto-launch into Big Picture. Users can flip
  // back to desktop mode from the Big Picture top menu.
  appMode: 'bigpicture',
  isLaunching: false,
  launchError: null,
  runningGameId: null,
  showLaunchSplash: false,
  profile: undefined,
  engineProfiles: [],
  activeEngineProfileId: null,
  userProfiles: [],
  activeUserProfileId: null,
  profileReady: false,

  loadGames: async () => {
    const games = await api.games.list();
    set({ games });
  },

  /**
   * Load the user profile from the backend's `app_settings` store. Used
   * on app boot to decide whether the onboarding flow should run, and
   * to populate the avatar / name in the top bar.
   */
  loadProfile: async () => {
    const settings = await api.settings.get();
    set({ profile: settings.profile });
  },

  updateProfile: async (req) => {
    const profile = await api.profile.update(req);
    set({ profile });
    return profile;
  },

  /**
   * Subscribe to Tauri backend events. Call once on app mount.
   * Returns an unsubscribe function.
   */
  initEvents: async () => {
    const unlisten = await listen<GameExitedPayload>('game-exited', (event) => {
      const { game_id, play_time_seconds, error_message, success } = event.payload;

      // Update the play time in the in-memory game list
      set((s) => ({
        runningGameId: null,
        games: s.games.map((g) =>
          g.id === game_id
            ? {
                ...g,
                play_time_seconds: g.play_time_seconds + play_time_seconds,
                last_played_at: new Date().toISOString(),
              }
            : g
        ),
        launchError: success ? null : (error_message ?? 'Game exited with an error'),
      }));
    });
    return unlisten;
  },

  selectGame: (id) => set({ selectedGameId: id }),

  setSearchQuery: (searchQuery) => set({ searchQuery }),

  setSortField: (sortField) => set({ sortField }),

  toggleSortDirection: () => set((s) => ({ sortAsc: !s.sortAsc })),

  setViewMode: (viewMode) => set({ viewMode }),

  setAppMode: (appMode) => set({ appMode }),

  launchGame: async (gameId, opts) => {
    const { isLaunching, runningGameId } = get();
    if (isLaunching || runningGameId) return;

    const input = useInputStore.getState();
    if (!opts?.confirmed && (input.settings?.ask_on_play ?? true)) {
      input.setPlayPrompt(gameId);
      return;
    }
    if (input.playPrompt) input.setPlayPrompt(null);

    set({ isLaunching: true, launchError: null, showLaunchSplash: true });
    setTimeout(() => set({ showLaunchSplash: false }), 15000);

    try {
      const result = await api.launch.game(gameId);
      set({ isLaunching: false, runningGameId: gameId });
      if (result.success && result.input_summary) {
        useInputStore.getState().setLastLaunch({
          gameId,
          summary: result.input_summary,
          notes: result.input_notes ?? [],
          setup: result.emulator_setup ?? [],
          at: Date.now(),
        });
      }
      if (!result.success && result.error_message) {
        set({ launchError: result.error_message, runningGameId: null });
      }
    } catch (e: unknown) {
      set({
        launchError: e instanceof Error ? e.message : String(e),
        isLaunching: false,
        runningGameId: null,
      });
    }
  },

  /**
   * Force-stop the currently running game. Idempotent: safe to call even
   * if the game has already exited (the backend treats a missing PID as
   * a no-op). The `runningGameId` will be cleared by the `game-exited`
   * event listener once the OS confirms the process is gone.
   */
  stopGame: async (gameId) => {
    try {
      await api.launch.stop(gameId);
    } catch (e: unknown) {
      set({ launchError: e instanceof Error ? e.message : String(e) });
    }
  },

  minimizeGame: async (gameId) => {
    try {
      await api.launch.minimize(gameId);
    } catch (e: unknown) {
      set({ launchError: e instanceof Error ? e.message : String(e) });
    }
  },

  clearLaunchError: () => set({ launchError: null }),

  loadEngineProfiles: async () => {
    const profiles = await api.engineProfiles.list();
    set({ engineProfiles: profiles });

    if (profiles.length === 1) {
      const selection = await api.engineProfiles.select(profiles[0].id);
      set({
        activeEngineProfileId: selection.engine_profile.id,
        userProfiles: selection.user_profiles,
        profileReady: true,
      });
      const defaultUser = selection.user_profiles.find((u) => u.is_default) ?? selection.user_profiles[0];
      if (defaultUser) {
        await api.userProfiles.select(defaultUser.id);
        set({ activeUserProfileId: defaultUser.id });
      }
    }
  },

  selectEngineProfile: async (id) => {
    const selection = await api.engineProfiles.select(id);
    set({
      activeEngineProfileId: selection.engine_profile.id,
      userProfiles: selection.user_profiles,
      profileReady: true,
      games: [],
    });
  },

  createEngineProfile: async (request) => {
    const ep = await api.engineProfiles.create(request);
    set((s) => ({ engineProfiles: [...s.engineProfiles, ep] }));
    return ep;
  },

  deleteEngineProfile: async (id) => {
    await api.engineProfiles.delete(id);
    set((s) => ({
      engineProfiles: s.engineProfiles.filter((p) => p.id !== id),
    }));
  },

  selectUserProfile: async (id) => {
    await api.userProfiles.select(id);
    set({ activeUserProfileId: id });
    // Controller settings are per profile.
    useInputStore.getState().load();
  },

  createUserProfile: async (request) => {
    const up = await api.userProfiles.create(request);
    set((s) => ({ userProfiles: [...s.userProfiles, up] }));
    return up;
  },

  deleteUserProfile: async (id) => {
    await api.userProfiles.delete(id);
    set((s) => ({
      userProfiles: s.userProfiles.filter((p) => p.id !== id),
    }));
  },

  toggleFavorite: async (gameId) => {
    const game = get().games.find((g) => g.id === gameId);
    if (!game) return;
    const updated = await api.games.update(gameId, { is_favorite: !game.is_favorite });
    if (updated) {
      set((s) => ({
        games: s.games.map((g) => (g.id === gameId ? updated : g)),
      }));
    }
  },

  deleteGame: async (gameId) => {
    await api.games.delete(gameId);
    set((s) => ({
      games: s.games.filter((g) => g.id !== gameId),
      selectedGameId: s.selectedGameId === gameId ? null : s.selectedGameId,
    }));
  },

  filteredGames: () => {
    const { games, searchQuery, sortField, sortAsc } = get();
    // Games with no displayable image are hidden from the library UI.
    let filtered = games.filter(hasDisplayableImage);
    if (searchQuery.trim()) {
      const q = searchQuery.toLowerCase();
      filtered = filtered.filter(
        (g) =>
          g.title.toLowerCase().includes(q) ||
          g.genres.some((genre) => genre.toLowerCase().includes(q)) ||
          g.developers.some((d) => d.toLowerCase().includes(q))
      );
    }
    filtered = [...filtered].sort((a, b) => {
      let va: string | number = a[sortField] ?? '';
      let vb: string | number = b[sortField] ?? '';
      if (typeof va === 'string') va = va.toLowerCase();
      if (typeof vb === 'string') vb = vb.toLowerCase();
      if (va < vb) return sortAsc ? -1 : 1;
      if (va > vb) return sortAsc ? 1 : -1;
      return 0;
    });
    return filtered;
  },

  selectedGame: () => {
    const { games, selectedGameId } = get();
    return games.find((g) => g.id === selectedGameId);
  },
}));

// Scripts store (per-game, loaded on demand)
interface ScriptsState {
  scripts: Record<string, LaunchScript[]>;
  loadScripts: (gameId: string) => Promise<void>;
  addScript: (script: LaunchScript) => void;
  removeScript: (gameId: string, scriptId: string) => void;
}

export const useScriptsStore = create<ScriptsState>((set) => ({
  scripts: {},

  loadScripts: async (gameId) => {
    const scripts = await api.scripts.list(gameId);
    set((s) => ({ scripts: { ...s.scripts, [gameId]: scripts } }));
  },

  addScript: (script) =>
    set((s) => ({
      scripts: {
        ...s.scripts,
        [script.game_id]: [...(s.scripts[script.game_id] ?? []), script],
      },
    })),

  removeScript: (gameId, scriptId) =>
    set((s) => ({
      scripts: {
        ...s.scripts,
        [gameId]: (s.scripts[gameId] ?? []).filter((sc) => sc.id !== scriptId),
      },
    })),
}));

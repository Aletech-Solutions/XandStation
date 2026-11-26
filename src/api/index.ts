import { invoke } from '@tauri-apps/api/core';
import type {
  DiagEvent,
  InputDevice,
  HidHideState,
  AppSettings,
  AutoFetchResult,
  ControllerOverride,
  ControllerSettings,
  ControllerSettingsPatch,
  HidHideStatus,
  InputPlan,
  CreateEngineProfileRequest,
  CreateUserProfileRequest,
  EngineProfile,
  EngineProfileSelection,
  KeyMapping,
  KeyMappingInput,
  ThemeConfig,
  TrailerSearchResult,
  CreateEmulatorProfileRequest,
  CreateEmulatorRequest,
  CreateGameRequest,
  CreateScriptRequest,
  Emulator,
  EmulatorDefinition,
  EmulatorProfile,
  EmulatorScanResult,
  ExecutableScanResult,
  Game,
  GameMetadata,
  ImportExecutableRequest,
  ImportRomRequest,
  LaunchGameResponse,
  LaunchScript,
  MetadataSearchResult,
  PhysicalController,
  Platform,
  ProviderInfo,
  RomScanResult,
  UpdateEmulatorProfileRequest,
  UpdateEmulatorRequest,
  UpdateEngineProfileRequest,
  UpdateGameRequest,
  UpdateProfileRequest,
  UpdateSettingsRequest,
  UpdateUserProfileRequest,
  UserProfile,
  UserProfileEntry,
  VaultConfig,
  VaultPeer,
  VaultTransfer,
  VaultCatalogEntry,
  FinalizeResult,
  DuplicateMatch,
  DiskUsageInfo,
  MarketplacePreviewCache,
  VigemStatus,
  YtdlpStatus,
} from '../types';

export const api = {
  games: {
    list: (): Promise<Game[]> => invoke('list_games'),
    get: (id: string): Promise<Game | null> => invoke('get_game', { id }),
    create: (request: CreateGameRequest): Promise<Game> => invoke('create_game', { request }),
    update: (id: string, request: UpdateGameRequest): Promise<Game | null> =>
      invoke('update_game', { id, request }),
    delete: (id: string): Promise<void> => invoke('delete_game', { id }),
  },

  scripts: {
    list: (gameId: string): Promise<LaunchScript[]> =>
      invoke('list_scripts', { gameId }),
    create: (request: CreateScriptRequest): Promise<LaunchScript> =>
      invoke('create_script', { request }),
    delete: (id: string): Promise<void> => invoke('delete_script', { id }),
  },

  launch: {
    game: (gameId: string): Promise<LaunchGameResponse> =>
      invoke('launch_game', { gameId }),
    stop: (gameId: string): Promise<void> => invoke('stop_game', { gameId }),
    minimize: (gameId: string): Promise<void> => invoke('minimize_game', { gameId }),
    /** Bring the running game's window to the front; true when it is. */
    focus: (gameId: string): Promise<boolean> => invoke('focus_running_game', { gameId }),
  },

  metadata: {
    listProviders: (): Promise<ProviderInfo[]> => invoke('list_metadata_providers'),
    search: (query: string, provider = 'steam'): Promise<MetadataSearchResult[]> =>
      invoke('search_metadata', { request: { query, provider } }),
    apply: (gameId: string, provider: string, externalId: string): Promise<GameMetadata> =>
      invoke('apply_metadata', { request: { game_id: gameId, provider, external_id: externalId } }),
    /** Fetch full metadata (including a real widescreen hero/background
     *  image) for a specific search candidate WITHOUT persisting anything —
     *  no DB write, no image download. Used for previewing high-res art for
     *  games not yet in the local library (e.g. while browsing the
     *  marketplace). */
    previewDetails: (provider: string, externalId: string): Promise<GameMetadata> =>
      invoke('preview_metadata_details', { request: { provider, external_id: externalId } }),
    autoFetch: (gameId: string, force: boolean): Promise<AutoFetchResult> =>
      invoke('auto_fetch_metadata', { request: { game_id: gameId, force } }),
    setCustomImage: (gameId: string, sourcePath: string, kind: 'cover' | 'hero'): Promise<Game> =>
      invoke('set_custom_game_image', {
        request: { game_id: gameId, source_path: sourcePath, kind },
      }),
  },

  marketplace: {
    /** Read the offline display cache for a marketplace catalog entry (keyed
     *  by the vault game's stable id). Pure DB read — instant, no network. */
    getPreviewCache: (cacheId: string): Promise<MarketplacePreviewCache | null> =>
      invoke('marketplace_preview_get', { cacheId }),
    /** Download+persist the enriched metadata (description, cover, hero,
     *  gameplay screenshots) so it renders offline afterward. */
    storePreviewCache: (cacheId: string, metadata: GameMetadata): Promise<MarketplacePreviewCache> =>
      invoke('marketplace_preview_store', { cacheId, metadata }),
  },

  settings: {
    get: (): Promise<AppSettings> => invoke('get_settings'),
    update: (request: UpdateSettingsRequest): Promise<AppSettings> =>
      invoke('update_settings', { request }),
  },

  profile: {
    update: (request: UpdateProfileRequest): Promise<UserProfile> =>
      invoke('update_profile', { request }),
  },

  emulators: {
    listPlatforms: (): Promise<Platform[]> => invoke('list_platforms'),
    listDefinitions: (): Promise<EmulatorDefinition[]> => invoke('list_emulator_definitions'),
    list: (): Promise<Emulator[]> => invoke('list_emulators'),
    create: (request: CreateEmulatorRequest): Promise<Emulator> =>
      invoke('create_emulator', { request }),
    update: (id: string, request: UpdateEmulatorRequest): Promise<Emulator | null> =>
      invoke('update_emulator', { id, request }),
    delete: (id: string): Promise<void> => invoke('delete_emulator', { id }),
    listProfiles: (emulatorId: string): Promise<EmulatorProfile[]> =>
      invoke('list_emulator_profiles', { emulatorId }),
    createProfile: (request: CreateEmulatorProfileRequest): Promise<EmulatorProfile> =>
      invoke('create_emulator_profile', { request }),
    updateProfile: (id: string, request: UpdateEmulatorProfileRequest): Promise<EmulatorProfile | null> =>
      invoke('update_emulator_profile', { id, request }),
    deleteProfile: (id: string): Promise<void> => invoke('delete_emulator_profile', { id }),
    launchStandalone: (id: string): Promise<void> => invoke('launch_emulator_standalone', { id }),
  },

  scan: {
    roms: (folder: string, platformId: string): Promise<RomScanResult[]> =>
      invoke('scan_roms', { folder, platformId }),
    forEmulators: (extraRoots?: string[]): Promise<EmulatorScanResult[]> =>
      invoke('scan_for_emulators', { extraRoots: extraRoots ?? [] }),
    executables: (folder: string, extensions?: string[]): Promise<ExecutableScanResult[]> =>
      invoke('scan_executables', { folder, extensions }),
    importRoms: (items: ImportRomRequest[]): Promise<Game[]> =>
      invoke('import_scanned_roms', { items }),
    importExecutables: (items: ImportExecutableRequest[]): Promise<Game[]> =>
      invoke('import_scanned_executables', { items }),
  },

  ytdlp: {
    status: (): Promise<YtdlpStatus> => invoke('ytdlp_status'),
    install: (): Promise<YtdlpStatus> => invoke('ytdlp_install'),
  },

  trailers: {
    /** Returns the absolute on-disk trailer path or `null` if none exists. */
    path: (gameId: string): Promise<string | null> =>
      invoke('get_trailer_path', { gameId }),
    /** Search YouTube and auto-download the first matching trailer. */
    download: (gameId: string, customQuery?: string): Promise<string> =>
      invoke('download_trailer_for_game', { gameId, customQuery: customQuery ?? null }),
    delete: (gameId: string): Promise<void> => invoke('delete_trailer_for_game', { gameId }),
    /** Search YouTube and return up to 10 results (no download). */
    search: (gameId: string, customQuery?: string): Promise<TrailerSearchResult[]> =>
      invoke('search_trailers_for_game', { gameId, customQuery: customQuery ?? null }),
    /** Download the specific YouTube URL the user chose from search results. */
    downloadByUrl: (gameId: string, videoUrl: string): Promise<string> =>
      invoke('download_trailer_for_game_by_url', { gameId, videoUrl }),
  },

  controllers: {
    /** Probe ViGEmBus driver status. Never throws. */
    vigemStatus: (): Promise<VigemStatus> => invoke('vigem_status'),
    /** Download and run the latest ViGEmBus installer. */
    vigemInstall: (): Promise<VigemStatus> => invoke('vigem_install'),
    /** List currently connected physical gamepads. */
    listDevices: (): Promise<PhysicalController[]> => invoke('controller_list_devices'),
    /** Read the global controller settings. */
    getSettings: (): Promise<ControllerSettings> => invoke('controller_get_settings'),
    /** Persist the global translation toggle (legacy: sets mode proxy/none). */
    setGlobalEnabled: (enabled: boolean): Promise<ControllerSettings> =>
      invoke('controller_set_global_enabled', { enabled }),
    /** Set global controller mode: 'proxy' | 'none'. */
    setGlobalMode: (mode: string): Promise<ControllerSettings> =>
      invoke('controller_set_global_mode', { mode }),
    /** Persist the path to DS4Windows.exe. */
    setDs4WindowsPath: (path: string | null): Promise<ControllerSettings> =>
      invoke('controller_set_ds4windows_path', { path }),
    /** Set per-game override: 'default' | 'always' | 'never' | 'ds4windows'. */
    setGameOverride: (gameId: string, overrideValue: ControllerOverride): Promise<void> =>
      invoke('controller_set_game_override', { gameId, overrideValue }),
    /** Update input-device settings (any subset). */
    updateSettings: (patch: ControllerSettingsPatch): Promise<ControllerSettings> =>
      invoke('controller_update_settings', { patch }),
    /** What will happen with controllers when `gameId` is launched now. */
    plan: (gameId?: string | null, device?: InputDevice | null): Promise<InputPlan> =>
      invoke('controller_plan', { gameId: gameId ?? null, device: device ?? null }),
    hidhideState: (): Promise<HidHideState> => invoke('hidhide_state'),
    /** Add XandStation (and DS4Windows) to HidHide's allow-list. May show a UAC prompt. */
    hidhideAllowXandstation: (): Promise<HidHideState> => invoke('hidhide_allow_xandstation'),
    /** Whether HidHide is installed. Never throws. */
    hidhideStatus: (): Promise<HidHideStatus> => invoke('hidhide_status'),
    /** Local controller diagnostics (nothing leaves the machine). */
    diagRecent: (afterSeq?: number | null, limit?: number): Promise<DiagEvent[]> =>
      invoke('diag_recent', { afterSeq: afterSeq ?? null, limit: limit ?? null }),
    diagClear: (): Promise<void> => invoke('diag_clear'),
    diagSetInputMonitor: (on: boolean): Promise<void> => invoke('diag_set_input_monitor', { on }),
    diagLogDir: (): Promise<string | null> => invoke('diag_log_dir'),
    diagReport: (): Promise<Record<string, unknown>> => invoke('diag_report'),
    /** Launch DS4Windows so the user can configure input mappings. */
    launchDs4Windows: (): Promise<void> => invoke('controller_launch_ds4windows'),
    /** Whether DS4Windows.exe is currently running. */
    ds4WindowsRunning: (): Promise<boolean> => invoke('controller_ds4windows_running'),
    /** Start DS4Windows silently in the background (the Settings on/off toggle). */
    startDs4Windows: (): Promise<void> => invoke('controller_start_ds4windows'),
    /** Kill DS4Windows.exe (the Settings on/off toggle). */
    stopDs4Windows: (): Promise<void> => invoke('controller_stop_ds4windows'),
  },

  keyMapping: {
    /** Return all key mappings saved for a game. */
    list: (gameId: string): Promise<KeyMapping[]> =>
      invoke('key_mapping_list', { gameId }),
    /** Save (replace) the full key mapping profile for a game. */
    save: (gameId: string, mappings: KeyMappingInput[]): Promise<KeyMapping[]> =>
      invoke('key_mapping_save', { gameId, mappings }),
    /** Delete all key mappings for a game. */
    delete: (gameId: string): Promise<void> =>
      invoke('key_mapping_delete', { gameId }),
  },

  rawSetting: {
    /** Read a raw key-value setting. Returns null if the key does not exist. */
    get: (key: string): Promise<string | null> =>
      invoke('get_raw_setting', { key }),
    /** Write (upsert) a raw key-value setting. */
    set: (key: string, value: string): Promise<void> =>
      invoke('set_raw_setting', { key, value }),
  },

  engineProfiles: {
    list: (): Promise<EngineProfile[]> =>
      invoke('list_engine_profiles'),
    create: (request: CreateEngineProfileRequest): Promise<EngineProfile> =>
      invoke('create_engine_profile', { request }),
    update: (id: string, request: UpdateEngineProfileRequest): Promise<EngineProfile | null> =>
      invoke('update_engine_profile', { id, request }),
    delete: (id: string): Promise<void> =>
      invoke('delete_engine_profile', { id }),
    select: (engineProfileId: string): Promise<EngineProfileSelection> =>
      invoke('select_engine_profile', { engineProfileId }),
  },

  userProfiles: {
    list: (engineProfileId: string): Promise<UserProfileEntry[]> =>
      invoke('list_user_profiles', { engineProfileId }),
    create: (request: CreateUserProfileRequest): Promise<UserProfileEntry> =>
      invoke('create_user_profile', { request }),
    update: (id: string, request: UpdateUserProfileRequest): Promise<UserProfileEntry | null> =>
      invoke('update_user_profile', { id, request }),
    delete: (id: string): Promise<void> =>
      invoke('delete_user_profile', { id }),
    select: (userProfileId: string): Promise<void> =>
      invoke('select_user_profile', { userProfileId }),
  },

  vault: {
    getConfig: (): Promise<VaultConfig> => invoke('vault_get_config'),
    setConfig: (host: string, port: number, token: string): Promise<void> =>
      invoke('vault_set_config', { host, port, token }),
    status: (): Promise<Record<string, unknown>> => invoke('vault_status'),
    listPeers: (): Promise<VaultPeer[]> => invoke('vault_list_peers'),
    archive: (gameId: string, peerId: string): Promise<VaultTransfer> =>
      invoke('vault_archive_game', { gameId, peerId }),
    findDuplicateArchive: (gameId: string, peerId: string): Promise<DuplicateMatch | null> =>
      invoke('vault_find_duplicate_archive', { gameId, peerId }),
    linkExistingArchive: (
      gameId: string,
      peerId: string,
      vaultGameId: string,
      expectedSizeBytes: number,
    ): Promise<Game> =>
      invoke('vault_link_existing_archive', {
        gameId,
        peerId,
        vaultGameId,
        expectedSizeBytes,
      }),
    restore: (gameId: string): Promise<VaultTransfer> =>
      invoke('vault_restore_game', { gameId }),
    transferStatus: (gameId: string): Promise<VaultTransfer | null> =>
      invoke('vault_get_transfer_status', { gameId }),
    finalizeRestore: (gameId: string): Promise<FinalizeResult> =>
      invoke('vault_finalize_restore', { gameId }),
    finalizePull: (vaultGameId: string): Promise<FinalizeResult> =>
      invoke('vault_finalize_pull', { vaultGameId }),
    suggestExecutables: (folderPath: string): Promise<string[]> =>
      invoke('vault_suggest_executables', { folderPath }),
    catalog: (): Promise<VaultCatalogEntry[]> => invoke('vault_get_catalog'),
    pull: (peerId: string, gameId: string): Promise<VaultTransfer> =>
      invoke('vault_pull_game', { peerId, gameId }),
    getTransfer: (transferId: string): Promise<VaultTransfer> =>
      invoke('vault_get_transfer', { transferId }),
    openDashboard: (): Promise<void> => invoke('vault_open_dashboard'),
  },

  storage: {
    listDriveUsage: (): Promise<DiskUsageInfo[]> => invoke('list_drive_usage'),
  },

  app: {
    /** Terminate XandStation (backend-side, so the vault node shuts down cleanly). */
    quit: (): Promise<void> => invoke('quit_app'),
  },
};

// ---------------------------------------------------------------------------
// Theme key used in app_settings
// ---------------------------------------------------------------------------

export const THEME_SETTING_KEY = 'ui.theme';

export const DEFAULT_THEME: ThemeConfig = {
  appTitle: 'Xandstation',
  appSubtitle: 'Gaming Hub',
  titleFontSize: 18,
  accentHue: 263,
  accentSaturation: 70,
  bgPrimary: '#09090b',
  bgSidebar: '#18181b',
  bgCard: '#27272a',
  textPrimary: '#f4f4f5',
  textSecondary: '#a1a1aa',
  textMuted: '#71717a',
  borderColor: '#3f3f46',
  sidebarWidth: 256,
  bpTitleFontSize: 20,
  bpTitleColor: '#ffffff',
  splashTitle: 'XANDSTATION',
  splashSubtitle: 'Royal',
  chipFontSize: 12,
  chipActiveColor: '#ffffff',
  chipInactiveColor: '#d4d4d8',
};

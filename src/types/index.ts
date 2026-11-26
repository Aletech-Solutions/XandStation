// ---------------------------------------------------------------------------
// Emulator types
// ---------------------------------------------------------------------------

export interface Platform {
  id: string;
  name: string;
  igdb_id?: number;
  extensions: string[];
}

export interface EmulatorDefinitionProfile {
  id: string;
  name: string;
  executable_pattern: string;
  startup_arguments: string;
  platforms: string[];
  image_extensions: string[];
  profile_files: string[];
}

export interface EmulatorDefinition {
  id: string;
  name: string;
  website: string;
  profiles: EmulatorDefinitionProfile[];
}

export interface Emulator {
  id: string;
  definition_id: string;
  name: string;
  install_dir: string;
  created_at: string;
  updated_at: string;
}

export interface CreateEmulatorRequest {
  definition_id: string;
  name: string;
  install_dir: string;
}

export interface UpdateEmulatorRequest {
  name?: string;
  install_dir?: string;
}

export type EmulatorProfileKind = 'builtin' | 'custom';

export interface EmulatorProfile {
  id: string;
  emulator_id: string;
  kind: EmulatorProfileKind;
  built_in_profile_id?: string;
  name: string;
  executable_path?: string;
  arguments_template: string;
  working_directory?: string;
  platforms: string[];
  created_at: string;
}

export interface CreateEmulatorProfileRequest {
  emulator_id: string;
  kind: EmulatorProfileKind;
  built_in_profile_id?: string;
  name: string;
  executable_path?: string;
  arguments_template: string;
  working_directory?: string;
  platforms: string[];
}

export interface UpdateEmulatorProfileRequest {
  name?: string;
  executable_path?: string;
  arguments_template?: string;
  working_directory?: string;
  platforms?: string[];
}

export interface RomScanResult {
  path: string;
  title: string;
  platform_id: string;
  extension: string;
}

export interface EmulatorScanResult {
  definition_id: string;
  profile_id: string;
  install_dir: string;
  executable_path: string;
  emulator_name: string;
  profile_name: string;
}

export interface ExecutableScanResult {
  path: string;
  title: string;
}

export interface ImportRomRequest {
  title: string;
  rom_path: string;
  platform_id: string;
  emulator_profile_id: string;
}

export interface ImportExecutableRequest {
  title: string;
  executable_path: string;
  platform?: string;
}

// ---------------------------------------------------------------------------
// Game
// ---------------------------------------------------------------------------

export interface Game {
  id: string;
  title: string;
  description?: string;
  /** Sanitized HTML description (Steam "About This Game", etc.) with image
   *  src attributes already pointing at locally cached files for offline use. */
  description_html?: string;
  cover_image_path?: string;
  hero_image_path?: string;
  icon_path?: string;
  install_directory?: string;
  executable_path: string;
  launch_arguments?: string;
  working_directory?: string;
  platform: string;
  genres: string[];
  developers: string[];
  publishers: string[];
  release_year?: number;
  play_time_seconds: number;
  last_played_at?: string;
  is_favorite: boolean;
  sort_title?: string;
  notes?: string;
  /** Local filesystem paths for cached in-game screenshots. Used as a
   *  background source and rendered as a thumbnail strip in the details
   *  page. Empty until metadata has been applied from a provider that
   *  exposes screenshots (Steam, IGDB). */
  screenshots: string[];
  emulator_profile_id?: string;
  rom_path?: string;
  /** Per-game controller translation override: null/'default' | 'always' | 'never' */
  controller_translation?: string | null;
  /** Manual "controller friendly" flag: null = unknown, true = friendly,
   *  false = not friendly (keyboard/mouse only). */
  controller_friendly?: boolean | null;
  /** XandVault storage state: 'local' | 'archived' | 'transferring'. */
  storage_status: string;
  /** Shared game id in the vault node catalog. */
  vault_game_id?: string | null;
  /** Vault peer id holding the files when archived. */
  vault_peer_id?: string | null;
  created_at: string;
  updated_at: string;
}

export interface VaultConfig {
  host: string;
  port: number;
  token: string;
  configured: boolean;
}

export interface VaultPeer {
  id: string;
  name: string;
  base_url: string;
  last_seen_at?: string | null;
}

export interface VaultTransfer {
  id: string;
  game_id: string;
  game_title: string;
  direction: string;
  status: string;
  bytes_total: number;
  bytes_done: number;
  error_message?: string | null;
}

/** A game as reported by a XandVault node's catalog (local or peer). */
export interface VaultGame {
  id: string;
  title: string;
  size_bytes: number;
  file_count: number;
  cover_image_path?: string | null;
  hero_image_path?: string | null;
  description?: string | null;
  genres: string[];
  developers: string[];
  publishers: string[];
  release_year?: number | null;
  location: string;
}

/** One row in the aggregated marketplace catalog: local vault game
 * (`peer_id: null`) or a game discovered on a paired peer. */
export interface VaultCatalogEntry {
  peer_id: string | null;
  peer_name: string | null;
  game: VaultGame;
}

/** Result of reconciling a game's launch config after a restore or
 * marketplace pull lands its files on this machine. `needs_manual_config`
 * means no usable metadata sidecar was found (or what it pointed at is
 * missing) and the user should confirm/point at the executable. */
export interface FinalizeResult {
  game: Game | null;
  needs_manual_config: boolean;
  folder_path?: string | null;
  suggested_executables: string[];
}

/** A peer catalog entry that already looks like a copy of the game being
 * archived (title + folder size match) — offered as a "link instead of
 * re-upload" shortcut before starting a real transfer. */
export interface DuplicateMatch {
  vault_game_id: string;
  title: string;
  remote_size_bytes: number;
  local_size_bytes: number;
}

/** Capacity/usage for a single local fixed drive, for the storage widget. */
export interface DiskUsageInfo {
  path: string;
  total_bytes: number;
  available_bytes: number;
  used_bytes: number;
  used_percent: number;
}

export interface LaunchScript {
  id: string;
  game_id: string;
  script_type: 'pre_launch' | 'post_exit';
  name: string;
  command: string;
  arguments?: string;
  working_directory?: string;
  run_on_error: boolean;
  sort_order: number;
  created_at: string;
}

export interface CreateGameRequest {
  title: string;
  description?: string;
  executable_path: string;
  launch_arguments?: string;
  working_directory?: string;
  install_directory?: string;
  platform?: string;
  genres?: string[];
  notes?: string;
  emulator_profile_id?: string;
  rom_path?: string;
  controller_translation?: string | null;
}

export interface UpdateGameRequest {
  title?: string;
  description?: string;
  description_html?: string;
  cover_image_path?: string;
  hero_image_path?: string;
  icon_path?: string;
  install_directory?: string;
  executable_path?: string;
  launch_arguments?: string;
  working_directory?: string;
  platform?: string;
  genres?: string[];
  developers?: string[];
  publishers?: string[];
  release_year?: number;
  is_favorite?: boolean;
  sort_title?: string;
  notes?: string;
  screenshots?: string[];
  emulator_profile_id?: string;
  rom_path?: string;
  controller_translation?: string | null;
  /** Tri-state: omit = leave unchanged, null = clear to unknown, true/false = set. */
  controller_friendly?: boolean | null;
}

export interface CreateScriptRequest {
  game_id: string;
  script_type: 'pre_launch' | 'post_exit';
  name: string;
  command: string;
  arguments?: string;
  working_directory?: string;
  run_on_error?: boolean;
  sort_order?: number;
}

export interface LaunchGameResponse {
  history_id: string;
  success: boolean;
  /** e.g. "PlayStation → virtual Xbox 360" — what the controller layer did. */
  input_summary?: string | null;
  /** Controller-layer problems (the game still launched). */
  input_notes?: string[];
  /** What XandStation changed in the emulator, e.g. "PCSX2: player 1 → PlayStation controller". */
  emulator_setup?: string[];
  exit_code?: number;
  error_message?: string;
  pre_script_log?: string;
  post_script_log?: string;
  play_time_seconds: number;
}

export interface MetadataSearchResult {
  external_id: string;
  title: string;
  release_year?: number;
  cover_url?: string;
  /** Additional cover URLs the UI walks through if `cover_url` 404s.
   *  Steam in particular returns a chain of library/capsule/header URLs
   *  because not every store-listed app has a 600x900 portrait box-art. */
  cover_url_fallbacks?: string[];
  provider: string;
}

export interface GameMetadata {
  title: string;
  description?: string;
  description_html?: string;
  cover_url?: string;
  hero_url?: string;
  cover_url_fallbacks?: string[];
  hero_url_fallbacks?: string[];
  screenshot_urls?: string[];
  genres: string[];
  developers: string[];
  publishers: string[];
  release_year?: number;
  external_id: string;
  provider: string;
}

/** Offline, display-only cache of enriched metadata for a marketplace catalog
 * entry (a game on a paired vault peer, not in the local library). Image
 * fields are absolute local filesystem paths once downloaded into the image
 * cache, so browsing keeps working with no network. Keyed by the vault game's
 * stable shared UUID. */
export interface MarketplacePreviewCache {
  id: string;
  description?: string | null;
  genres: string[];
  developers: string[];
  publishers: string[];
  release_year?: number | null;
  cover_path?: string | null;
  hero_path?: string | null;
  screenshot_paths: string[];
  cached_at: string;
}

export type SortField = 'title' | 'last_played_at' | 'play_time_seconds' | 'created_at';
export type ViewMode = 'grid' | 'list';
export type AppMode = 'desktop' | 'bigpicture';

export interface UserProfile {
  name?: string;
  avatar_path?: string;
  onboarded: boolean;
}

/**
 * Reflects whether yt-dlp has been installed by the app and which
 * version is on disk. Populated by the `ytdlp_status` Tauri command.
 */
export interface YtdlpStatus {
  installed: boolean;
  version?: string | null;
  path?: string | null;
}

// ---------------------------------------------------------------------------
// Trailer search types
// ---------------------------------------------------------------------------

export interface TrailerSearchResult {
  id: string;
  title: string;
  channel?: string | null;
  /** Duration in seconds */
  duration_seconds?: number | null;
  thumbnail_url?: string | null;
  /** Full YouTube watch URL ready for download */
  webpage_url: string;
  view_count?: number | null;
}

// ---------------------------------------------------------------------------
// Controller compatibility types
// ---------------------------------------------------------------------------

export interface VigemStatus {
  installed: boolean;
  version?: string | null;
  /** True when the driver is present and `connect()` succeeded. */
  can_create_virtual: boolean;
}

export type ControllerKind = 'xbox' | 'ds4' | 'ds5' | 'switch' | 'generic';

export interface PhysicalController {
  id: string;
  name: string;
  kind: ControllerKind;
  /** True = Xbox-family, already XInput-native. False = needs translation. */
  native_xinput: boolean;
  vendor_id?: number | null;
  product_id?: number | null;
  /** "wgi" = fully readable; "xinput" = only XInput sees it (hidden from XandStation). */
  via?: 'wgi' | 'xinput' | string;
}

/** Per-game controller override value.
 *  default    = follow the selected input device
 *  keymap     = controller buttons → keyboard keys
 *  always     = force virtual Xbox 360 (XInput) for non-Xbox pads
 *  dinput     = Xbox pad → virtual DualShock 4 (DirectInput-only classics)
 *  ds4windows = run DS4Windows for this game
 *  never      = raw input, no translation (anti-cheat) */
export type ControllerOverride = 'default' | 'always' | 'never' | 'ds4windows' | 'keymap' | 'dinput';

/** What the user is playing with. */
export type InputDevice = 'auto' | 'keyboard' | 'xbox' | 'playstation';

/** How a PlayStation pad becomes an Xbox pad. */
export type Ds4Backend = 'builtin' | 'ds4windows';

export type InputLayer = 'native' | 'virtual_xbox' | 'virtual_ds4' | 'ds4_windows' | 'keymap';

/** What happens with controllers when a game is launched (from the backend
 *  resolver, so it always matches what the launcher really does). */
export interface InputPlan {
  device: Exclude<InputDevice, 'auto'>;
  auto_detected: boolean;
  layer: InputLayer;
  source: 'non_xbox' | 'xbox';
  hide_physical: boolean;
  stop_ds4windows: boolean;
  title: string;
  detail: string;
  warnings: string[];
}

export interface HidHideStatus {
  installed: boolean;
  cli_path?: string | null;
}

export interface ControllerSettingsPatch {
  input_device?: InputDevice;
  ds4_backend?: Ds4Backend;
  stick_deadzone?: number;
  hide_physical?: boolean;
  emulator_controllers?: boolean;
  emulator_fullscreen?: boolean;
  emulator_low_latency?: boolean;
  ask_on_play?: boolean;
}

export interface KeyMapping {
  id: string;
  game_id: string;
  /** Canonical gilrs input name, e.g. "South", "DPadUp", "LeftStickUp". */
  gamepad_input: string;
  /** Keyboard key name, e.g. "Z", "Space", "Enter", "ArrowUp". */
  keyboard_key: string;
  created_at: string;
}

export interface KeyMappingInput {
  gamepad_input: string;
  keyboard_key: string;
}

/** One local diagnostics event (see services/diag.rs). */
export interface DiagEvent {
  seq: number;
  ts: string;
  category: 'pads' | 'input' | 'plan' | 'layer' | 'emulator' | 'launch' | 'session' | string;
  level: 'debug' | 'info' | 'warn' | 'error';
  message: string;
  game_id?: string;
  data?: unknown;
}

export interface ControllerSettings {
  global_enabled: boolean;
  /** Legacy: "proxy" | "none". Superseded by `input_device`. */
  global_mode: string;
  ds4windows_path?: string | null;
  input_device: InputDevice;
  ds4_backend: Ds4Backend;
  /** Radial stick deadzone for the built-in layer, 0–30 %. */
  stick_deadzone: number;
  /** Hide the real pad from games with HidHide while translating. */
  hide_physical: boolean;
  /** Point supported emulators' player 1 at the chosen device before launch. */
  emulator_controllers: boolean;
  /** Start every emulated game fullscreen. */
  emulator_fullscreen: boolean;
  /** Switch supported emulators to their lowest-input-lag display settings. */
  emulator_low_latency: boolean;
  /** Ask which controller to use every time Play is pressed. */
  ask_on_play: boolean;
}

/** What HidHide is doing (see services/hidhide.rs). */
export interface HidHideState {
  installed: boolean;
  readable: boolean;
  cloak_on?: boolean | null;
  hidden_devices: string[];
  allowed_apps: string[];
  xandstation_allowed?: boolean | null;
  hidden_families: string[];
  error?: string;
}

export interface AppSettings {
  rawg_api_key?: string;
  igdb_client_id?: string;
  igdb_client_secret?: string;
  steamgriddb_api_key?: string;
  profile: UserProfile;
}

export interface UpdateSettingsRequest {
  rawg_api_key?: string;
  igdb_client_id?: string;
  igdb_client_secret?: string;
  steamgriddb_api_key?: string;
}

export interface UpdateProfileRequest {
  /** New display name. Pass an empty string to clear it. */
  name?: string;
  /** Local file path to copy as the avatar. Pass empty string to clear. */
  avatar_source_path?: string;
  /** Set true to flip the onboarding flag on. Cannot be set back to false. */
  mark_onboarded?: boolean;
}

export interface ProviderInfo {
  id: string;
  label: string;
  requires_api_key: boolean;
  description: string;
}

// ---------------------------------------------------------------------------
// UI Theme
// ---------------------------------------------------------------------------

export interface ThemeConfig {
  /** Brand title shown in the sidebar header. */
  appTitle: string;
  /** Subtitle shown under the brand title. */
  appSubtitle: string;
  /** Font size of the brand title in px. */
  titleFontSize: number;
  /** HSL hue of the accent color (0–360). */
  accentHue: number;
  /** HSL saturation of the accent color (0–100). */
  accentSaturation: number;
  /** Main background color. */
  bgPrimary: string;
  /** Sidebar background color. */
  bgSidebar: string;
  /** Card/panel background color. */
  bgCard: string;
  /** Primary text color. */
  textPrimary: string;
  /** Secondary text color. */
  textSecondary: string;
  /** Muted/placeholder text color. */
  textMuted: string;
  /** Default border color. */
  borderColor: string;
  /** Sidebar width in px. */
  sidebarWidth: number;
  /** Big Picture top-bar wordmark font size in px. */
  bpTitleFontSize: number;
  /** Big Picture top-bar wordmark color (CSS color string). */
  bpTitleColor: string;
  /** Splash screen main title (appears letter-by-letter). */
  splashTitle: string;
  /** Splash screen subtitle shown below the title (e.g. "Royal"). */
  splashSubtitle: string;
  /** Category chip label font size in px (Big Picture mode). */
  chipFontSize: number;
  /** Category chip active (selected) text color. */
  chipActiveColor: string;
  /** Category chip inactive text color. */
  chipInactiveColor: string;
}

// ---------------------------------------------------------------------------
// Engine & User Profiles
// ---------------------------------------------------------------------------

export interface EngineProfile {
  id: string;
  name: string;
  subtitle?: string;
  icon_path?: string;
  db_filename: string;
  sort_order: number;
  created_at: string;
  updated_at: string;
}

export interface CreateEngineProfileRequest {
  name: string;
  subtitle?: string;
}

export interface UpdateEngineProfileRequest {
  name?: string;
  subtitle?: string;
  icon_path?: string;
  sort_order?: number;
}

export interface UserProfileEntry {
  id: string;
  engine_profile_id: string;
  name: string;
  avatar_path?: string;
  is_default: boolean;
  created_at: string;
  updated_at: string;
}

export interface CreateUserProfileRequest {
  engine_profile_id: string;
  name: string;
}

export interface UpdateUserProfileRequest {
  name?: string;
  avatar_source_path?: string;
  is_default?: boolean;
}

export interface EngineProfileSelection {
  engine_profile: EngineProfile;
  user_profiles: UserProfileEntry[];
}

// ---------------------------------------------------------------------------
// Auto-fetch metadata types
// ---------------------------------------------------------------------------

export interface AutoFetchMetadataRequest {
  game_id: string;
  force: boolean;
}

export interface AutoFetchResult {
  game_id: string;
  status: string;
  provider?: string;
  matched_title?: string;
  error?: string;
}

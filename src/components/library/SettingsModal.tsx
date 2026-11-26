import { useEffect, useState, useRef, useCallback } from 'react';
import { CustomizeTab } from './CustomizeTab';
import {
  ExternalLink,
  Eye,
  EyeOff,
  Check,
  Download,
  Loader2,
  RefreshCw,
  Video,
  Gamepad2,
  Activity,
  Wifi,
  WifiOff,
  FolderOpen,
  Play,
  Plus,
  Trash2,
  Layers,
  User,
  ImageIcon,
  Images,
  LayoutGrid,
  HardDrive,
  RotateCcw,
} from 'lucide-react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import { api } from '../../api';
import { useLibraryStore } from '../../store';
import { Modal } from '../ui/Modal';
import { Button } from '../ui/Button';
import { BulkTrailerModal } from './BulkTrailerModal';
import { BulkMetadataModal } from './BulkMetadataModal';
import { StorageDrivesSection } from './StorageDrivesSection';
import type { ControllerSettings, HidHideState, HidHideStatus, PhysicalController, VigemStatus, YtdlpStatus } from '../../types';
import {
  DeviceGlyph,
  InputDeviceCards,
  InputPlanLine,
  useInputPlan,
  useInputSettings,
} from '../controller/InputDevice';
import { useInputStore } from '../../store/input';

interface SettingsModalProps {
  open: boolean;
  onClose: () => void;
}

export function SettingsModal({ open: isOpen, onClose }: SettingsModalProps) {
  const [rawgKey, setRawgKey] = useState('');
  const [hasRawg, setHasRawg] = useState(false);
  const [igdbId, setIgdbId] = useState('');
  const [igdbSecret, setIgdbSecret] = useState('');
  const [hasIgdb, setHasIgdb] = useState(false);
  const [sgdbKey, setSgdbKey] = useState('');
  const [hasSgdb, setHasSgdb] = useState(false);
  const [revealRawg, setRevealRawg] = useState(false);
  const [revealIgdb, setRevealIgdb] = useState(false);
  const [revealSgdb, setRevealSgdb] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState('');

  // yt-dlp & trailer state
  const [ytdlp, setYtdlp] = useState<YtdlpStatus>({ installed: false });
  const [installingYtdlp, setInstallingYtdlp] = useState(false);
  const [ytdlpError, setYtdlpError] = useState('');
  const [showBulkTrailers, setShowBulkTrailers] = useState(false);
  const [showBulkMetadata, setShowBulkMetadata] = useState(false);

  // Background mode: "trailers" (default) or "screenshots"
  const [bgMode, setBgMode] = useState<'trailers' | 'screenshots'>('trailers');

  // Big Picture template
  const [bpTemplate, setBpTemplate] = useState<string>('default');

  // Controller compatibility state
  const [vigem, setVigem] = useState<VigemStatus>({ installed: false, can_create_virtual: false });
  const [installingVigem, setInstallingVigem] = useState(false);
  const [vigemError, setVigemError] = useState('');
  const [ctrlSettings, setCtrlSettings] = useState<ControllerSettings>({
    global_enabled: true,
    global_mode: 'proxy',
    ds4windows_path: null,
    input_device: 'auto',
    ds4_backend: 'builtin',
    stick_deadzone: 8,
    hide_physical: false,
    emulator_controllers: true,
    emulator_fullscreen: true,
    emulator_low_latency: true,
    ask_on_play: true,
  });
  const [devices, setDevices] = useState<PhysicalController[]>([]);
  const [refreshingDevices, setRefreshingDevices] = useState(false);
  const [savingDs4Path, setSavingDs4Path] = useState(false);
  const [ds4Running, setDs4Running] = useState(false);
  const [ds4Toggling, setDs4Toggling] = useState(false);
  const [hidhide, setHidhide] = useState<HidHideStatus>({ installed: false });
  const [hhState, setHhState] = useState<HidHideState | null>(null);
  const [hhFixing, setHhFixing] = useState(false);
  const [hhError, setHhError] = useState('');
  useEffect(() => {
    api.controllers.hidhideState().then(setHhState).catch(() => setHhState(null));
  }, []);
  const allowInHidHide = async () => {
    setHhFixing(true);
    setHhError('');
    try {
      setHhState(await api.controllers.hidhideAllowXandstation());
      useInputStore.getState().touch();
    } catch (e) {
      setHhError(e instanceof Error ? e.message : String(e));
    } finally {
      setHhFixing(false);
    }
  };

  // Input device (keyboard / Xbox / PlayStation / auto) — shared store so the
  // Play-button pickers stay in sync with this section.
  const inputSettings = useInputSettings();
  const patchInput = useInputStore((s) => s.patch);
  const loadInput = useInputStore((s) => s.load);
  const touchInput = useInputStore((s) => s.touch);
  const generalPlan = useInputPlan(null);
  const [deadzoneDraft, setDeadzoneDraft] = useState(8);
  useEffect(() => {
    if (inputSettings) setDeadzoneDraft(inputSettings.stick_deadzone);
  }, [inputSettings?.stick_deadzone]);

  // --- XandVault storage ---
  const [vaultHost, setVaultHost] = useState('localhost');
  const [vaultPort, setVaultPort] = useState('8787');
  const [vaultToken, setVaultToken] = useState('');
  const [revealVaultToken, setRevealVaultToken] = useState(false);
  const [savingVault, setSavingVault] = useState(false);
  const [vaultTesting, setVaultTesting] = useState(false);
  const [vaultOnline, setVaultOnline] = useState<boolean | null>(null);
  const [vaultError, setVaultError] = useState('');

  // Keep the DS4Windows toggle honest while the modal is open — it can be
  // closed externally (taskbar, Task Manager) or started/stopped by a game
  // session's per-game override without going through this toggle at all.
  useEffect(() => {
    if (!isOpen) return;
    const poll = () => api.controllers.ds4WindowsRunning().then(setDs4Running).catch(console.error);
    const id = setInterval(poll, 4000);
    return () => clearInterval(id);
  }, [isOpen]);

  useEffect(() => {
    if (!isOpen) return;
    setSaved(false);
    setError('');
    setYtdlpError('');
    api.settings
      .get()
      .then((s) => {
        setRawgKey(s.rawg_api_key ?? '');
        setHasRawg(Boolean(s.rawg_api_key));
        setIgdbId(s.igdb_client_id ?? '');
        setIgdbSecret(s.igdb_client_secret ?? '');
        setHasIgdb(Boolean(s.igdb_client_id && s.igdb_client_secret));
        setSgdbKey(s.steamgriddb_api_key ?? '');
        setHasSgdb(Boolean(s.steamgriddb_api_key));
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)));
    api.ytdlp
      .status()
      .then(setYtdlp)
      .catch((e) => setYtdlpError(e instanceof Error ? e.message : String(e)));
    api.rawSetting
      .get('bg_mode')
      .then((v: string | null) => setBgMode(v === 'screenshots' ? 'screenshots' : 'trailers'))
      .catch(console.error);
    api.rawSetting
      .get('bp_template')
      .then((v: string | null) => setBpTemplate(v || 'default'))
      .catch(console.error);
    api.controllers.vigemStatus().then(setVigem).catch(console.error);
    api.controllers.hidhideStatus().then(setHidhide).catch(console.error);
    loadInput();
    api.controllers.getSettings().then(setCtrlSettings).catch(console.error);
    api.controllers.listDevices().then(setDevices).catch(console.error);
    api.controllers.ds4WindowsRunning().then(setDs4Running).catch(console.error);
    api.vault
      .getConfig()
      .then((c) => {
        setVaultHost(c.host);
        setVaultPort(String(c.port));
        setVaultToken(c.token);
        setVaultOnline(null);
      })
      .catch(console.error);
  }, [isOpen]);

  const handleSaveVault = async () => {
    setSavingVault(true);
    setVaultError('');
    try {
      await api.vault.setConfig(vaultHost.trim(), Number(vaultPort) || 8787, vaultToken.trim());
    } catch (e: unknown) {
      setVaultError(e instanceof Error ? e.message : String(e));
    } finally {
      setSavingVault(false);
    }
  };

  const handleUseLocalNode = async () => {
    setSavingVault(true);
    setVaultError('');
    try {
      // Clearing the token makes XandStation re-adopt the embedded node's
      // own generated host/port/token on the next config read.
      await api.vault.setConfig('localhost', 8787, '');
      const c = await api.vault.getConfig();
      setVaultHost(c.host);
      setVaultPort(String(c.port));
      setVaultToken(c.token);
      setVaultOnline(null);
    } catch (e: unknown) {
      setVaultError(e instanceof Error ? e.message : String(e));
    } finally {
      setSavingVault(false);
    }
  };

  const handleTestVault = async () => {
    setVaultTesting(true);
    setVaultError('');
    try {
      await api.vault.setConfig(vaultHost.trim(), Number(vaultPort) || 8787, vaultToken.trim());
      await api.vault.status();
      setVaultOnline(true);
    } catch (e: unknown) {
      setVaultOnline(false);
      setVaultError(e instanceof Error ? e.message : String(e));
    } finally {
      setVaultTesting(false);
    }
  };

  const handleInstallYtdlp = async () => {
    setInstallingYtdlp(true);
    setYtdlpError('');
    try {
      const status = await api.ytdlp.install();
      setYtdlp(status);
    } catch (e: unknown) {
      setYtdlpError(e instanceof Error ? e.message : String(e));
    } finally {
      setInstallingYtdlp(false);
    }
  };

  const handleInstallVigem = async () => {
    setInstallingVigem(true);
    setVigemError('');
    try {
      const status = await api.controllers.vigemInstall();
      setVigem(status);
      touchInput();
    } catch (e: unknown) {
      setVigemError(e instanceof Error ? e.message : String(e));
    } finally {
      setInstallingVigem(false);
    }
  };

  const handlePickDs4Path = async () => {
    const path = await openDialog({
      multiple: false,
      filters: [{ name: 'DS4Windows', extensions: ['exe'] }],
    });
    if (typeof path !== 'string' || !path) return;
    setSavingDs4Path(true);
    try {
      const s = await api.controllers.setDs4WindowsPath(path);
      setCtrlSettings(s);
      setVigemError('');
      touchInput();
    } catch (e: unknown) {
      setVigemError(e instanceof Error ? e.message : String(e));
    } finally {
      setSavingDs4Path(false);
    }
  };

  const handleClearDs4Path = async () => {
    setSavingDs4Path(true);
    try {
      const s = await api.controllers.setDs4WindowsPath(null);
      setCtrlSettings(s);
      touchInput();
    } catch (e: unknown) {
      setVigemError(e instanceof Error ? e.message : String(e));
    } finally {
      setSavingDs4Path(false);
    }
  };

  const handleToggleDs4Running = async () => {
    setDs4Toggling(true);
    try {
      if (ds4Running) {
        await api.controllers.stopDs4Windows();
        setDs4Running(false);
      } else {
        await api.controllers.startDs4Windows();
        setDs4Running(true);
      }
      setVigemError('');
    } catch (e: unknown) {
      setVigemError(e instanceof Error ? e.message : String(e));
      // Re-sync with reality in case the action partially succeeded.
      api.controllers.ds4WindowsRunning().then(setDs4Running).catch(console.error);
    } finally {
      setDs4Toggling(false);
    }
  };

  const handleRefreshDevices = async () => {
    setRefreshingDevices(true);
    try {
      const devs = await api.controllers.listDevices();
      setDevices(devs);
    } finally {
      setRefreshingDevices(false);
    }
  };

  const handleSave = async () => {
    setSaving(true);
    setError('');
    try {
      const result = await api.settings.update({
        rawg_api_key: rawgKey.trim(),
        igdb_client_id: igdbId.trim(),
        igdb_client_secret: igdbSecret.trim(),
        steamgriddb_api_key: sgdbKey.trim(),
      });
      setHasRawg(Boolean(result.rawg_api_key));
      setHasIgdb(Boolean(result.igdb_client_id && result.igdb_client_secret));
      setHasSgdb(Boolean(result.steamgriddb_api_key));
      setSaved(true);
      setTimeout(() => setSaved(false), 2000);
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal open={isOpen} onClose={onClose} title="Settings" size="lg">
      <div className="space-y-6">
        <section className="bg-emerald-950/30 border border-emerald-800/40 rounded-xl px-3 py-2 text-xs text-emerald-200">
          <strong className="text-emerald-100">Steam Store</strong> and{' '}
          <strong className="text-emerald-100">Wikipedia</strong> are enabled by default — no key
          required. Configure RAWG, IGDB, or SteamGridDB below for richer coverage.
        </section>

        {/* RAWG */}
        <section>
          <h3 className="text-sm font-semibold text-zinc-200 mb-1">
            RAWG.io <span className="text-zinc-500 text-xs ml-1">(optional)</span>
            {hasRawg && (
              <span className="ml-2 text-xs text-emerald-400">configured</span>
            )}
          </h3>
          <p className="text-xs text-zinc-400 mb-3">
            Free API key needed. Sign up at{' '}
            <button
              onClick={() => openUrl('https://rawg.io/apidocs').catch(console.error)}
              className="text-violet-400 hover:text-violet-300 underline inline-flex items-center gap-1"
            >
              rawg.io/apidocs
              <ExternalLink size={11} />
            </button>
            .
          </p>

          <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
            API Key
          </label>
          <div className="flex gap-2">
            <input
              type={revealRawg ? 'text' : 'password'}
              className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-2 focus:ring-violet-500/70 font-mono"
              placeholder={hasRawg ? '••••••••••••••••' : 'Paste your RAWG API key'}
              value={rawgKey}
              onChange={(e) => setRawgKey(e.target.value)}
            />
            <Button
              variant="secondary"
              size="sm"
              onClick={() => setRevealRawg(!revealRawg)}
              title={revealRawg ? 'Hide' : 'Show'}
            >
              {revealRawg ? <EyeOff size={14} /> : <Eye size={14} />}
            </Button>
          </div>
        </section>

        {/* IGDB */}
        <section>
          <h3 className="text-sm font-semibold text-zinc-200 mb-1">
            IGDB <span className="text-zinc-500 text-xs ml-1">(optional)</span>
            {hasIgdb && (
              <span className="ml-2 text-xs text-emerald-400">configured</span>
            )}
          </h3>
          <p className="text-xs text-zinc-400 mb-3">
            IGDB uses Twitch OAuth. Register a free application at{' '}
            <button
              onClick={() => openUrl('https://dev.twitch.tv/console/apps').catch(console.error)}
              className="text-violet-400 hover:text-violet-300 underline inline-flex items-center gap-1"
            >
              dev.twitch.tv/console/apps
              <ExternalLink size={11} />
            </button>
            , then paste the Client ID and Client Secret here.
          </p>

          <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
            Twitch Client ID
          </label>
          <input
            className="w-full rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-2 focus:ring-violet-500/70 font-mono mb-3"
            placeholder="abcdef1234567890..."
            value={igdbId}
            onChange={(e) => setIgdbId(e.target.value)}
          />

          <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
            Twitch Client Secret
          </label>
          <div className="flex gap-2">
            <input
              type={revealIgdb ? 'text' : 'password'}
              className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-2 focus:ring-violet-500/70 font-mono"
              placeholder={hasIgdb ? '••••••••••••••••' : 'Paste your client secret'}
              value={igdbSecret}
              onChange={(e) => setIgdbSecret(e.target.value)}
            />
            <Button
              variant="secondary"
              size="sm"
              onClick={() => setRevealIgdb(!revealIgdb)}
              title={revealIgdb ? 'Hide' : 'Show'}
            >
              {revealIgdb ? <EyeOff size={14} /> : <Eye size={14} />}
            </Button>
          </div>
        </section>

        {/* SteamGridDB */}
        <section>
          <h3 className="text-sm font-semibold text-zinc-200 mb-1">
            SteamGridDB <span className="text-zinc-500 text-xs ml-1">(optional)</span>
            {hasSgdb && (
              <span className="ml-2 text-xs text-emerald-400">configured</span>
            )}
          </h3>
          <p className="text-xs text-zinc-400 mb-3">
            Community-curated game art — covers, heroes, logos. Great for retro &amp; emulated games.
            Log in with Steam at{' '}
            <button
              onClick={() => openUrl('https://www.steamgriddb.com/profile/preferences/api').catch(console.error)}
              className="underline text-violet-300 hover:text-violet-200"
            >
              steamgriddb.com
            </button>{' '}
            and copy your API key.
          </p>
          <div className="flex items-center gap-2">
            <input
              type={revealSgdb ? 'text' : 'password'}
              className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-2 focus:ring-violet-500/70 font-mono"
              placeholder={hasSgdb ? '••••••••••••••••' : 'Paste your SteamGridDB API key'}
              value={sgdbKey}
              onChange={(e) => setSgdbKey(e.target.value)}
            />
            <Button
              variant="secondary"
              size="sm"
              onClick={() => setRevealSgdb(!revealSgdb)}
              title={revealSgdb ? 'Hide' : 'Show'}
            >
              {revealSgdb ? <EyeOff size={14} /> : <Eye size={14} />}
            </Button>
          </div>
        </section>

        <p className="text-xs text-zinc-500">
          Stored locally in the app database. Environment variables{' '}
          <code className="text-zinc-300">RAWG_API_KEY</code>,{' '}
          <code className="text-zinc-300">IGDB_CLIENT_ID</code>,{' '}
          <code className="text-zinc-300">IGDB_CLIENT_SECRET</code>, and{' '}
          <code className="text-zinc-300">STEAMGRIDDB_API_KEY</code> are used as fallback.
        </p>

        {/* ----------------- Metadata ----------------- */}
        <section className="border-t border-zinc-800 pt-5">
          <h3 className="text-sm font-semibold text-zinc-200 mb-1 flex items-center gap-2">
            <ImageIcon size={14} className="text-violet-300" />
            Metadata
          </h3>
          <p className="text-xs text-zinc-400 mb-4">
            Automatically fetch cover images, hero backgrounds, descriptions,
            genres, and more for your entire library. Uses Steam and Wikipedia by
            default (no key needed). If a SteamGridDB key is configured, it will
            also be used as a fallback for cover art.
          </p>
          <Button
            variant="secondary"
            onClick={() => setShowBulkMetadata(true)}
          >
            <ImageIcon size={14} className="mr-2" />
            Fetch metadata for all games…
          </Button>
        </section>

        {/* ----------------- Big Picture Template ----------------- */}
        <section className="border-t border-zinc-800 pt-5">
          <h3 className="text-sm font-semibold text-zinc-200 mb-1 flex items-center gap-2">
            <LayoutGrid size={14} className="text-violet-300" />
            Big Picture Template
          </h3>
          <p className="text-xs text-zinc-400 mb-4">
            Choose the visual layout for Big Picture mode.
          </p>
          <div className="flex gap-3">
            {[
              { id: 'default', label: 'Default', desc: 'PS5-style horizontal tile row with hero art backgrounds' },
              { id: 'switchin', label: 'Switchin', desc: 'Nintendo Switch-style card carousel with bottom action bar' },
            ].map((tpl) => (
              <button
                key={tpl.id}
                onClick={() => {
                  setBpTemplate(tpl.id);
                  api.rawSetting.set('bp_template', tpl.id).catch(console.error);
                  window.dispatchEvent(new CustomEvent('bp-template-changed', { detail: tpl.id }));
                }}
                className={[
                  'flex-1 flex flex-col items-center gap-2 px-4 py-3 rounded-xl border transition-all text-sm',
                  bpTemplate === tpl.id
                    ? 'border-violet-500/60 bg-violet-500/10 text-white'
                    : 'border-zinc-700 bg-zinc-900/40 text-zinc-400 hover:bg-zinc-800/60',
                ].join(' ')}
              >
                <LayoutGrid size={20} />
                {tpl.label}
              </button>
            ))}
          </div>
          <p className="text-[11px] text-zinc-500 mt-2">
            {bpTemplate === 'default'
              ? 'Classic layout with category tabs, large hero backgrounds, and trailer playback.'
              : 'Switch-inspired layout with centered card carousel and bottom navigation icons.'}
          </p>
        </section>

        {/* ----------------- XandVault Storage ----------------- */}
        <section className="border-t border-zinc-800 pt-5">
          <h3 className="text-sm font-semibold text-zinc-200 mb-1 flex items-center gap-2">
            <HardDrive size={14} className="text-sky-300" />
            Cold Storage (XandVault)
          </h3>
          <p className="text-xs text-zinc-400 mb-4">
            XandStation bundles and auto-runs a local ("hot") XandVault node
            on this PC — it needs local disk access to archive/restore your
            games. Add your cold-storage server as a peer from the node's
            dashboard. Only override the fields below for an advanced setup
            (e.g. pointing at a node running elsewhere).
          </p>

          <div className="space-y-3">
            <div className="flex gap-3">
              <div className="flex-1">
                <label className="block text-xs text-zinc-400 mb-1">Node host</label>
                <input
                  type="text"
                  value={vaultHost}
                  onChange={(e) => setVaultHost(e.target.value)}
                  placeholder="localhost"
                  className="w-full rounded-lg bg-zinc-900/60 border border-zinc-700 px-3 py-2 text-sm text-zinc-100 outline-none focus:border-sky-500"
                />
              </div>
              <div className="w-24">
                <label className="block text-xs text-zinc-400 mb-1">Port</label>
                <input
                  type="number"
                  min={1}
                  max={65535}
                  value={vaultPort}
                  onChange={(e) => setVaultPort(e.target.value)}
                  placeholder="8787"
                  className="w-full rounded-lg bg-zinc-900/60 border border-zinc-700 px-3 py-2 text-sm text-zinc-100 outline-none focus:border-sky-500"
                />
              </div>
            </div>
            <div>
              <label className="block text-xs text-zinc-400 mb-1">
                Node API key
              </label>
              <div className="flex gap-2">
                <input
                  type={revealVaultToken ? 'text' : 'password'}
                  value={vaultToken}
                  onChange={(e) => setVaultToken(e.target.value)}
                  placeholder="Paste the node's api_token"
                  className="flex-1 rounded-lg bg-zinc-900/60 border border-zinc-700 px-3 py-2 text-sm text-zinc-100 outline-none focus:border-sky-500"
                />
                <Button
                  variant="ghost"
                  onClick={() => setRevealVaultToken((v) => !v)}
                  title={revealVaultToken ? 'Hide' : 'Reveal'}
                >
                  {revealVaultToken ? <EyeOff size={16} /> : <Eye size={16} />}
                </Button>
              </div>
            </div>

            <div className="flex items-center gap-2">
              <Button onClick={handleSaveVault} disabled={savingVault}>
                {savingVault ? <Loader2 size={16} className="animate-spin" /> : <Check size={16} />}
                Save
              </Button>
              <Button variant="ghost" onClick={handleTestVault} disabled={vaultTesting}>
                {vaultTesting ? <Loader2 size={16} className="animate-spin" /> : <RefreshCw size={16} />}
                Test connection
              </Button>
              <Button variant="ghost" onClick={() => api.vault.openDashboard().catch(console.error)}>
                <ExternalLink size={16} />
                Open dashboard
              </Button>
              <Button variant="ghost" onClick={handleUseLocalNode} disabled={savingVault} title="Re-adopt the embedded node's own host/port/token">
                <RotateCcw size={16} />
                Use embedded local node
              </Button>
              {vaultOnline === true && (
                <span className="flex items-center gap-1 text-xs text-emerald-300">
                  <Wifi size={14} /> Connected
                </span>
              )}
              {vaultOnline === false && (
                <span className="flex items-center gap-1 text-xs text-red-300">
                  <WifiOff size={14} /> Offline
                </span>
              )}
            </div>
            {vaultError && (
              <p className="text-xs text-red-400">{vaultError}</p>
            )}
          </div>
        </section>

        {/* ----------------- Storage / Drives ----------------- */}
        <StorageDrivesSection />

        {/* ----------------- Background Mode ----------------- */}
        <section className="border-t border-zinc-800 pt-5">
          <h3 className="text-sm font-semibold text-zinc-200 mb-1 flex items-center gap-2">
            <Images size={14} className="text-violet-300" />
            Background Mode
          </h3>
          <p className="text-xs text-zinc-400 mb-4">
            Choose what plays behind the library when you focus a game in Big
            Picture mode.
          </p>
          <div className="flex gap-3">
            <button
              onClick={() => {
                setBgMode('trailers');
                api.rawSetting.set('bg_mode', 'trailers').catch(console.error);
              }}
              className={[
                'flex-1 flex flex-col items-center gap-2 px-4 py-3 rounded-xl border transition-all text-sm',
                bgMode === 'trailers'
                  ? 'border-violet-500/60 bg-violet-500/10 text-white'
                  : 'border-zinc-700 bg-zinc-900/40 text-zinc-400 hover:bg-zinc-800/60',
              ].join(' ')}
            >
              <Video size={20} />
              Trailers
            </button>
            <button
              onClick={() => {
                setBgMode('screenshots');
                api.rawSetting.set('bg_mode', 'screenshots').catch(console.error);
              }}
              className={[
                'flex-1 flex flex-col items-center gap-2 px-4 py-3 rounded-xl border transition-all text-sm',
                bgMode === 'screenshots'
                  ? 'border-violet-500/60 bg-violet-500/10 text-white'
                  : 'border-zinc-700 bg-zinc-900/40 text-zinc-400 hover:bg-zinc-800/60',
              ].join(' ')}
            >
              <Images size={20} />
              Screenshots
            </button>
          </div>
          <p className="text-[11px] text-zinc-500 mt-2">
            {bgMode === 'trailers'
              ? 'Video trailers play after focusing a game for 5 seconds.'
              : 'Screenshots cycle with a fade every 3 seconds after focusing a game.'}
          </p>
        </section>

        {/* ----------------- Trailers ----------------- */}
        <section className="border-t border-zinc-800 pt-5">
          <h3 className="text-sm font-semibold text-zinc-200 mb-1 flex items-center gap-2">
            <Video size={14} className="text-violet-300" />
            Trailers
          </h3>
          <p className="text-xs text-zinc-400 mb-4">
            Use{' '}
            <button
              onClick={() => openUrl('https://github.com/yt-dlp/yt-dlp').catch(console.error)}
              className="text-violet-400 hover:text-violet-300 underline inline-flex items-center gap-1"
            >
              yt-dlp
              <ExternalLink size={11} />
            </button>{' '}
            to fetch official YouTube trailers for your library. Trailers play
            automatically as ambient backgrounds in Big Picture after focusing
            a game for 5 seconds.
          </p>

          {/* yt-dlp status row */}
          <div className="flex items-center gap-3 bg-zinc-900/60 border border-zinc-800 rounded-xl px-3 py-2.5 mb-3">
            <span
              className={[
                'w-2 h-2 rounded-full',
                ytdlp.installed ? 'bg-emerald-400' : 'bg-zinc-600',
              ].join(' ')}
              aria-hidden
            />
            <div className="min-w-0 flex-1">
              <div className="text-xs font-medium text-zinc-200">
                yt-dlp{' '}
                {ytdlp.installed ? (
                  <span className="text-emerald-300 font-mono">
                    {ytdlp.version ?? 'installed'}
                  </span>
                ) : (
                  <span className="text-zinc-500">not installed</span>
                )}
              </div>
              {ytdlp.installed && ytdlp.path && (
                <div
                  className="text-[10px] text-zinc-500 font-mono truncate"
                  title={ytdlp.path}
                >
                  {ytdlp.path}
                </div>
              )}
            </div>
            <Button
              variant="secondary"
              size="sm"
              onClick={handleInstallYtdlp}
              disabled={installingYtdlp}
            >
              {installingYtdlp ? (
                <Loader2 size={13} className="animate-spin mr-1.5" />
              ) : ytdlp.installed ? (
                <RefreshCw size={13} className="mr-1.5" />
              ) : (
                <Download size={13} className="mr-1.5" />
              )}
              {installingYtdlp
                ? 'Downloading…'
                : ytdlp.installed
                  ? 'Update'
                  : 'Install yt-dlp'}
            </Button>
          </div>

          {ytdlpError && (
            <div className="bg-red-900/30 border border-red-700/50 rounded-lg px-3 py-2 text-xs text-red-300 mb-3">
              {ytdlpError}
            </div>
          )}

          <Button
            variant="secondary"
            onClick={() => setShowBulkTrailers(true)}
            disabled={!ytdlp.installed}
            title={
              ytdlp.installed
                ? 'Open the bulk trailer downloader'
                : 'Install yt-dlp first'
            }
          >
            <Video size={14} className="mr-2" />
            Search & download trailers…
          </Button>
        </section>

        {/* ----------------- Controller Compatibility ----------------- */}
        <section className="border-t border-zinc-800 pt-5">
          <h3 className="text-sm font-semibold text-zinc-200 mb-1 flex items-center gap-2">
            <Gamepad2 size={14} className="text-violet-300" />
            Controllers
          </h3>
          <p className="text-xs text-zinc-400 mb-3">
            Pick what you play with. Every time you press Play, XandStation sets up the matching
            compatibility layer. You can also switch it next to any Play button.
          </p>
          <label className="mb-3 flex items-start gap-3 cursor-pointer select-none">
            <input
              type="checkbox"
              className="mt-0.5 accent-violet-500"
              checked={inputSettings?.ask_on_play ?? true}
              onChange={(e) => patchInput({ ask_on_play: e.target.checked })}
            />
            <span>
              <span className="text-xs text-zinc-200">Ask which controller every time I press Play</span>
              <span className="block text-[10px] text-zinc-500 mt-0.5">
                Shows a quick picker (keyboard, Xbox, PlayStation) with what will be set up for that game.
              </span>
            </span>
          </label>
          <button
            type="button"
            onClick={() => useInputStore.getState().setDiagOpen(true)}
            className="mb-3 flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs text-zinc-200 hover:border-violet-500/60 hover:text-white"
          >
            <Activity size={13} className="text-violet-300" /> Diagnostics
            <span className="text-zinc-500">· see what was detected and what happened on Play (Ctrl+Shift+D)</span>
          </button>

          <InputDeviceCards />

          {/* What happens on Play, right now */}
          <div className="mt-3 mb-4 rounded-xl border border-zinc-800 bg-zinc-950/60 px-3 py-2.5">
            <p className="text-[10px] uppercase tracking-wide text-zinc-500 mb-1">When you press Play</p>
            <InputPlanLine plan={generalPlan} showDetail />
          </div>

          <p className="text-xs font-medium text-zinc-400 uppercase tracking-wide mb-2">
            Drivers &amp; tools
          </p>
          <p className="text-xs text-zinc-500 mb-3">
            The built-in layer creates virtual controllers with the open-source{' '}
            <button
              onClick={() =>
                openUrl('https://github.com/nefarius/ViGEmBus').catch(console.error)
              }
              className="text-violet-400 hover:text-violet-300 underline inline-flex items-center gap-1"
            >
              ViGEmBus
              <ExternalLink size={11} />
            </button>{' '}
            kernel driver.
          </p>

          {/* ViGEmBus driver status */}
          <div className="flex items-center gap-3 bg-zinc-900/60 border border-zinc-800 rounded-xl px-3 py-2.5 mb-3">
            <span
              className={[
                'w-2 h-2 rounded-full',
                vigem.can_create_virtual ? 'bg-emerald-400' : 'bg-zinc-600',
              ].join(' ')}
              aria-hidden
            />
            <div className="min-w-0 flex-1">
              <div className="text-xs font-medium text-zinc-200">
                ViGEmBus driver{' '}
                {vigem.can_create_virtual ? (
                  <span className="text-emerald-300">installed</span>
                ) : (
                  <span className="text-zinc-500">not installed</span>
                )}
              </div>
              <div className="text-[10px] text-zinc-500">
                {vigem.can_create_virtual
                  ? 'Virtual Xbox 360 controllers can be created.'
                  : 'Install the driver to enable translation.'}
              </div>
            </div>
            <Button
              variant="secondary"
              size="sm"
              onClick={handleInstallVigem}
              disabled={installingVigem}
            >
              {installingVigem ? (
                <Loader2 size={13} className="animate-spin mr-1.5" />
              ) : vigem.can_create_virtual ? (
                <RefreshCw size={13} className="mr-1.5" />
              ) : (
                <Download size={13} className="mr-1.5" />
              )}
              {installingVigem
                ? 'Installing…'
                : vigem.can_create_virtual
                  ? 'Reinstall'
                  : 'Install ViGEmBus'}
            </Button>
          </div>

          {vigemError && (
            <div className="bg-red-900/30 border border-red-700/50 rounded-lg px-3 py-2 text-xs text-red-300 mb-3">
              {vigemError}
            </div>
          )}

          {/* Per-device options */}
          {(inputSettings?.input_device === 'playstation' || inputSettings?.input_device === 'auto') && inputSettings && (
            <div className="border border-zinc-800 rounded-xl p-3 mb-3 bg-zinc-900/40 space-y-3">
              <p className="text-xs font-semibold text-zinc-200 flex items-center gap-2">
                <DeviceGlyph device="playstation" size={15} /> PlayStation controller
              </p>
              <div role="radiogroup" aria-label="PlayStation translation" className="grid grid-cols-2 gap-2">
                {(
                  [
                    {
                      id: 'builtin',
                      label: 'Built-in (recommended)',
                      hint: 'Virtual Xbox 360 via ViGEmBus. Plugged in before the game starts and kept alive through Bluetooth drops, so GTA IV-era games keep it as player 1.',
                    },
                    {
                      id: 'ds4windows',
                      label: 'DS4Windows',
                      hint: 'Use your DS4Windows profiles (macros, gyro, lightbar). Started before the game, closed after.',
                    },
                  ] as const
                ).map(({ id, label, hint }) => {
                  const active = inputSettings.ds4_backend === id;
                  const missing = id === 'ds4windows' && !ctrlSettings.ds4windows_path;
                  return (
                    <button
                      key={id}
                      type="button"
                      role="radio"
                      aria-checked={active}
                      onClick={() => patchInput({ ds4_backend: id })}
                      className={[
                        'text-left rounded-lg border px-3 py-2 transition-colors',
                        active
                          ? 'bg-violet-600/15 border-violet-500 text-white'
                          : 'bg-zinc-900 border-zinc-800 text-zinc-300 hover:border-zinc-600',
                      ].join(' ')}
                    >
                      <div className="text-xs font-semibold">{label}</div>
                      <div className="text-[10px] text-zinc-500 mt-0.5 leading-snug">{hint}</div>
                      {missing && (
                        <div className="text-[10px] text-amber-400 mt-1">Set the DS4Windows path below first.</div>
                      )}
                      {id === 'builtin' && !vigem.can_create_virtual && (
                        <div className="text-[10px] text-amber-400 mt-1">Needs ViGEmBus (install below).</div>
                      )}
                    </button>
                  );
                })}
              </div>

              {inputSettings.ds4_backend === 'builtin' && (
                <>
                  <div>
                    <div className="flex items-center justify-between mb-1">
                      <label htmlFor="stick-deadzone" className="text-xs text-zinc-300">
                        Stick deadzone
                      </label>
                      <span className="text-xs tabular-nums text-zinc-400">{deadzoneDraft}%</span>
                    </div>
                    <input
                      id="stick-deadzone"
                      type="range"
                      min={0}
                      max={30}
                      step={1}
                      value={deadzoneDraft}
                      onChange={(e) => setDeadzoneDraft(Number(e.target.value))}
                      onPointerUp={() => patchInput({ stick_deadzone: deadzoneDraft })}
                      onKeyUp={() => patchInput({ stick_deadzone: deadzoneDraft })}
                      className="w-full accent-violet-500"
                    />
                    <p className="text-[10px] text-zinc-500 mt-0.5">
                      Raise it if the camera or character drifts with the stick at rest (common on worn DualShock 4s). 8% suits most pads.
                    </p>
                  </div>

                  <label className="flex items-start gap-3 cursor-pointer select-none">
                    <input
                      type="checkbox"
                      className="mt-0.5 accent-violet-500"
                      checked={inputSettings.hide_physical}
                      onChange={(e) => patchInput({ hide_physical: e.target.checked })}
                    />
                    <span>
                      <span className="text-xs text-zinc-200">Hide the real controller from games</span>
                      <span className="block text-[10px] text-zinc-500 mt-0.5">
                        Stops double input in games that read both the PlayStation pad and the virtual Xbox pad. Uses HidHide
                        {hidhide.installed ? ' (installed)' : ' (not installed — see below)'}; needs XandStation running as administrator.
                      </span>
                    </span>
                  </label>
                </>
              )}
            </div>
          )}

          {(inputSettings?.input_device === 'xbox' || inputSettings?.input_device === 'auto') && (
            <div className="border border-zinc-800 rounded-xl p-3 mb-3 bg-zinc-900/40">
              <p className="text-xs font-semibold text-zinc-200 flex items-center gap-2 mb-1.5">
                <DeviceGlyph device="xbox" size={15} /> Xbox controller
              </p>
              <ul className="text-[11px] text-zinc-400 space-y-1 list-disc pl-4">
                <li>Passed straight to the game as XInput, no extra software.</li>
                <li>DS4Windows is closed before launch so its virtual pads can&apos;t take the player 1 slot (GTA IV and other GFWL-era games only listen to player 1).</li>
                <li>
                  Very old DirectInput-only games (pre-2006) see an Xbox pad with both triggers on one axis. Set that game&apos;s
                  controller option to <span className="text-zinc-200">Virtual DualShock 4</span> in Edit Game.
                </li>
                <li>Keyboard-only games: use <span className="text-zinc-200">Key mapping</span> in Edit Game — it now works with Xbox pads too.</li>
              </ul>
            </div>
          )}

          {inputSettings?.input_device === 'keyboard' && (
            <div className="border border-zinc-800 rounded-xl p-3 mb-3 bg-zinc-900/40 text-[11px] text-zinc-400">
              Games launch with no controller translation, and DS4Windows is closed so no virtual pad sends stray input.
              Per-game controller options are ignored while Keyboard is selected.
            </div>
          )}

          {/* Emulators: automatic controller setup + fullscreen */}
          {inputSettings && (
            <div className="border border-zinc-800 rounded-xl p-3 mb-4 bg-zinc-900/40">
              <p className="text-xs font-semibold text-zinc-200 flex items-center gap-2 mb-1">
                <Gamepad2 size={15} className="text-violet-400" /> Emulators
              </p>
              <p className="text-[11px] text-zinc-500 mb-2.5">
                PCSX2, RPCS3, Xenia, Cemu, Ryujinx and DuckStation read Xbox and PlayStation pads themselves, so no virtual
                pad is used for them.
              </p>
              <label className="flex items-start gap-3 cursor-pointer select-none mb-2.5">
                <input
                  type="checkbox"
                  className="mt-0.5 accent-violet-500"
                  checked={inputSettings.emulator_controllers}
                  onChange={(e) => patchInput({ emulator_controllers: e.target.checked })}
                />
                <span>
                  <span className="text-xs text-zinc-200">Set up controllers automatically</span>
                  <span className="block text-[10px] text-zinc-500 mt-0.5">
                    Before an emulated game starts, the emulator&apos;s player 1 is switched to what you picked (keyboard, Xbox or
                    PlayStation). Tweaks you make inside the emulator are remembered for each controller type, and each settings
                    file is backed up once as <span className="font-mono">.xandstation-backup</span>.
                  </span>
                </span>
              </label>
              <label className="flex items-start gap-3 cursor-pointer select-none">
                <input
                  type="checkbox"
                  className="mt-0.5 accent-violet-500"
                  checked={inputSettings.emulator_fullscreen}
                  onChange={(e) => patchInput({ emulator_fullscreen: e.target.checked })}
                />
                <span>
                  <span className="text-xs text-zinc-200">Always start emulated games fullscreen</span>
                  <span className="block text-[10px] text-zinc-500 mt-0.5">
                    Turns on the emulator&apos;s own &quot;start fullscreen&quot; setting and adds its fullscreen flag, even for
                    windowed emulator profiles.
                  </span>
                </span>
              </label>
              <label className="flex items-start gap-3 cursor-pointer select-none">
                <input
                  type="checkbox"
                  className="mt-0.5 accent-violet-500"
                  checked={inputSettings.emulator_low_latency}
                  onChange={(e) => patchInput({ emulator_low_latency: e.target.checked })}
                />
                <span>
                  <span className="text-xs text-zinc-200">Low input lag in emulators</span>
                  <span className="block text-[10px] text-zinc-500 mt-0.5">
                    Shows each frame as soon as it&apos;s ready instead of queuing it (PCSX2 &quot;Optimal Frame Pacing&quot;).
                    Cuts up to two frames of lag. Turn it off if a game stutters.
                  </span>
                </span>
              </label>
            </div>
          )}

          {/* DS4Windows path + Open button — always visible so the user
              can configure DS4Windows profiles. Per-game "DS4Windows" override
              uses this path to auto-launch/stop DS4Windows around the game. */}
          <div className="mb-4">
            <p className="text-xs font-medium text-zinc-400 uppercase tracking-wide mb-1.5">
              DS4Windows path <span className="normal-case text-zinc-600">(optional)</span>
            </p>
            <div className="flex gap-2 items-center">
              <input
                readOnly
                className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-xs text-zinc-300 font-mono placeholder-zinc-600 focus:outline-none"
                placeholder="Not configured — click Browse"
                value={ctrlSettings.ds4windows_path ?? ''}
              />
              <Button
                variant="secondary"
                size="sm"
                onClick={handlePickDs4Path}
                disabled={savingDs4Path}
                title="Browse for DS4Windows.exe"
              >
                <FolderOpen size={13} />
              </Button>
              {ctrlSettings.ds4windows_path && (
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={handleClearDs4Path}
                  disabled={savingDs4Path}
                  title="Clear path"
                >
                  ×
                </Button>
              )}
            </div>
            <div className="flex items-center gap-3 mt-1.5">
              {ctrlSettings.ds4windows_path ? (
                <div>
                  <p className="text-[10px] text-emerald-400">DS4Windows.exe configured</p>
                  <p className="text-[10px] text-zinc-500 mt-0.5">
                    Tip: Enable &quot;Exclusive Mode&quot; in DS4Windows profiles so games only see the virtual Xbox controller.
                  </p>
                </div>
              ) : (
                <p className="text-[10px] text-zinc-500">
                  For games that need gamepad-to-keyboard mapping, set DS4Windows per-game in Edit Game.
                </p>
              )}
              {ctrlSettings.ds4windows_path && (
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={async () => {
                    try {
                      await api.controllers.launchDs4Windows();
                    } catch (e: unknown) {
                      setVigemError(e instanceof Error ? e.message : String(e));
                    }
                  }}
                  title="Open DS4Windows to configure input mappings"
                >
                  <Play size={13} className="mr-1" />
                  Open DS4Windows
                </Button>
              )}
            </div>

            {/* Run/kill toggle — separate from "Open DS4Windows" above:
                that opens the full configuration UI, this just silently
                starts/stops the background service so it's ready for
                gameplay (works the same from desktop or Big Picture
                Settings). Turning it off force-kills the process. */}
            {ctrlSettings.ds4windows_path && (
              <label className="flex items-center gap-3 cursor-pointer select-none mt-3">
                <div
                  className={[
                    'relative w-9 h-5 rounded-full transition-colors duration-200 shrink-0',
                    ds4Running ? 'bg-emerald-500' : 'bg-zinc-700',
                    ds4Toggling ? 'opacity-40 pointer-events-none' : '',
                  ].join(' ')}
                  onClick={() => !ds4Toggling && handleToggleDs4Running()}
                  role="switch"
                  aria-checked={ds4Running}
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if ((e.key === ' ' || e.key === 'Enter') && !ds4Toggling) {
                      e.preventDefault();
                      handleToggleDs4Running();
                    }
                  }}
                >
                  <span
                    className={[
                      'absolute top-0.5 left-0.5 w-4 h-4 rounded-full bg-white shadow transition-transform duration-200',
                      ds4Running ? 'translate-x-4' : '',
                    ].join(' ')}
                  />
                </div>
                <div>
                  <span className="text-sm text-zinc-200">
                    {ds4Toggling ? 'Working…' : ds4Running ? 'DS4Windows is running' : 'Run DS4Windows now'}
                  </span>
                  <p className="text-[10px] text-zinc-500 mt-0.5">
                    Turn on to start it in the background for gameplay right away; turn off to kill it. Works from Big Picture Settings too.
                  </p>
                </div>
              </label>
            )}
          </div>

          {/* HidHide (optional) */}
          <div className="flex items-center gap-3 bg-zinc-900/60 border border-zinc-800 rounded-xl px-3 py-2.5 mb-4">
            <span
              className={['w-2 h-2 rounded-full', hidhide.installed ? 'bg-emerald-400' : 'bg-zinc-600'].join(' ')}
              aria-hidden
            />
            <div className="min-w-0 flex-1">
              <div className="text-xs font-medium text-zinc-200">
                HidHide{' '}
                {hidhide.installed ? (
                  <span className="text-emerald-300">installed</span>
                ) : (
                  <span className="text-zinc-500">not installed (optional)</span>
                )}
              </div>
              <div className="text-[10px] text-zinc-500">
                {hhState?.readable && hhState.cloak_on && hhState.xandstation_allowed === false && hhState.hidden_devices.length > 0 ? (
                  <span className="text-amber-300">
                    Hiding {hhState.hidden_devices.length} controller(s) ({hhState.hidden_families.join(', ')}) from XandStation, so
                    XandStation can&apos;t read them.
                  </span>
                ) : hhState?.readable && hhState.xandstation_allowed ? (
                  <span>XandStation is on HidHide&apos;s allow-list, so it sees every controller.</span>
                ) : hhState?.installed && !hhState.readable ? (
                  <span>Couldn&apos;t read HidHide&apos;s settings without administrator rights.</span>
                ) : (
                  <span>Only needed for &quot;Hide the real controller from games&quot;.</span>
                )}
                {hhError && <span className="block text-red-400">{hhError}</span>}
              </div>
            </div>
            {hidhide.installed && hhState?.xandstation_allowed !== true && (
              <Button variant="secondary" size="sm" onClick={allowInHidHide} disabled={hhFixing}>
                {hhFixing ? 'Asking Windows…' : 'Allow XandStation in HidHide'}
              </Button>
            )}
            {!hidhide.installed && (
              <Button
                variant="secondary"
                size="sm"
                onClick={() => openUrl('https://github.com/nefarius/HidHide/releases').catch(console.error)}
              >
                <ExternalLink size={13} className="mr-1.5" />
                Get HidHide
              </Button>
            )}
          </div>

          {/* Connected gamepads */}
          <div className="flex items-center justify-between mb-1.5">
            <span className="text-xs font-medium text-zinc-400 uppercase tracking-wide">
              Connected Gamepads
            </span>
            <button
              onClick={handleRefreshDevices}
              className="flex items-center gap-1 text-[11px] text-violet-400 hover:text-violet-300"
            >
              {refreshingDevices ? (
                <Loader2 size={11} className="animate-spin" />
              ) : (
                <RefreshCw size={11} />
              )}
              Refresh
            </button>
          </div>
          <div className="border border-zinc-800 rounded-xl overflow-hidden">
            {devices.length === 0 ? (
              <div className="px-4 py-3 text-xs text-zinc-500">
                No gamepads detected. Connect a controller and click Refresh.
              </div>
            ) : (
              <ul>
                {devices.map((d) => (
                  <li
                    key={d.id}
                    className="flex items-center gap-3 px-3 py-2 border-b border-zinc-900 last:border-b-0"
                  >
                    {d.native_xinput ? (
                      <Wifi size={13} className="text-emerald-400 shrink-0" />
                    ) : (
                      <WifiOff size={13} className="text-amber-400 shrink-0" />
                    )}
                    <span className="text-xs text-zinc-200 flex-1 truncate">{d.name}</span>
                    <span
                      className={[
                        'text-[10px] uppercase tracking-wide px-2 py-0.5 rounded-full border shrink-0',
                        d.native_xinput
                          ? 'text-emerald-300 border-emerald-800/50 bg-emerald-900/20'
                          : 'text-amber-300 border-amber-800/50 bg-amber-900/20',
                      ].join(' ')}
                    >
                      {d.native_xinput ? 'XInput' : 'Will be translated'}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </div>

          {/* Live Gamepad API monitor */}
          <LiveGamepadMonitor />
        </section>

        {/* ── Profiles ──────────────────────────────────────────── */}
        <ProfilesSection />

        {/* ── Customize ─────────────────────────────────────────── */}
        <section>
          <h2 className="text-base font-semibold text-zinc-100 mb-4">Customize</h2>
          <CustomizeTab />
        </section>

        {error && (
          <div className="bg-red-900/30 border border-red-700/50 rounded-lg px-3 py-2 text-sm text-red-300">
            {error}
          </div>
        )}

        <div className="flex gap-3 pt-2 items-center">
          <Button onClick={handleSave} disabled={saving} className="justify-center">
            {saving ? 'Saving…' : 'Save Settings'}
          </Button>
          {saved && (
            <span className="flex items-center gap-1 text-sm text-green-400">
              <Check size={14} /> Saved
            </span>
          )}
          <Button variant="secondary" onClick={onClose} className="ml-auto">
            Close
          </Button>
        </div>
      </div>
      <BulkTrailerModal
        open={showBulkTrailers}
        onClose={() => setShowBulkTrailers(false)}
      />
      <BulkMetadataModal
        open={showBulkMetadata}
        onClose={() => setShowBulkMetadata(false)}
      />
    </Modal>
  );
}

// ---------------------------------------------------------------------------
// Profiles management sub-component
// ---------------------------------------------------------------------------

function ProfilesSection() {
  const {
    engineProfiles,
    activeEngineProfileId,
    userProfiles,
    createEngineProfile,
    deleteEngineProfile,
    createUserProfile,
    deleteUserProfile,
  } = useLibraryStore();

  const [showNewEngine, setShowNewEngine] = useState(false);
  const [newEngineName, setNewEngineName] = useState('');
  const [newEngineSubtitle, setNewEngineSubtitle] = useState('');
  const [showNewUser, setShowNewUser] = useState(false);
  const [newUserName, setNewUserName] = useState('');
  const [error, setError] = useState('');
  const [deletingId, setDeletingId] = useState<string | null>(null);

  const handleCreateEngine = async () => {
    if (!newEngineName.trim()) return;
    setError('');
    try {
      await createEngineProfile({
        name: newEngineName.trim(),
        subtitle: newEngineSubtitle.trim() || undefined,
      });
      setShowNewEngine(false);
      setNewEngineName('');
      setNewEngineSubtitle('');
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const handleDeleteEngine = async (id: string) => {
    setError('');
    setDeletingId(id);
    try {
      await deleteEngineProfile(id);
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setDeletingId(null);
    }
  };

  const handleCreateUser = async () => {
    if (!newUserName.trim() || !activeEngineProfileId) return;
    setError('');
    try {
      await createUserProfile({
        engine_profile_id: activeEngineProfileId,
        name: newUserName.trim(),
      });
      setShowNewUser(false);
      setNewUserName('');
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const handleDeleteUser = async (id: string) => {
    setError('');
    setDeletingId(id);
    try {
      await deleteUserProfile(id);
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setDeletingId(null);
    }
  };

  return (
    <section className="border-t border-zinc-800 pt-5">
      <h3 className="text-sm font-semibold text-zinc-200 mb-1 flex items-center gap-2">
        <Layers size={14} className="text-violet-300" />
        Engine Profiles
      </h3>
      <p className="text-xs text-zinc-400 mb-4">
        Each engine profile has its own game library and theme. Emulators are
        shared across all profiles.
      </p>

      <div className="space-y-2 mb-3">
        {engineProfiles.map((ep) => (
          <div
            key={ep.id}
            className={[
              'flex items-center gap-3 px-3 py-2.5 rounded-xl border',
              ep.id === activeEngineProfileId
                ? 'border-violet-600/50 bg-violet-950/20'
                : 'border-zinc-800 bg-zinc-900/40',
            ].join(' ')}
          >
            <div className="w-8 h-8 rounded-full bg-gradient-to-br from-violet-500 to-amber-500 flex items-center justify-center text-white text-sm font-bold shrink-0">
              {ep.name.charAt(0).toUpperCase()}
            </div>
            <div className="flex-1 min-w-0">
              <div className="text-xs font-medium text-zinc-200 truncate">
                {ep.name}
                {ep.id === activeEngineProfileId && (
                  <span className="ml-2 text-[10px] text-violet-400 uppercase tracking-widest">
                    Active
                  </span>
                )}
              </div>
              {ep.subtitle && (
                <div className="text-[10px] text-zinc-500 italic">{ep.subtitle}</div>
              )}
            </div>
            {engineProfiles.length > 1 && ep.id !== activeEngineProfileId && (
              <button
                onClick={() => handleDeleteEngine(ep.id)}
                disabled={deletingId === ep.id}
                className="text-zinc-600 hover:text-red-400 transition-colors p-1"
                title="Delete profile"
              >
                {deletingId === ep.id ? (
                  <Loader2 size={13} className="animate-spin" />
                ) : (
                  <Trash2 size={13} />
                )}
              </button>
            )}
          </div>
        ))}
      </div>

      {!showNewEngine ? (
        <button
          onClick={() => setShowNewEngine(true)}
          className="flex items-center gap-2 text-xs text-violet-400 hover:text-violet-300 mb-4"
        >
          <Plus size={13} />
          New engine profile
        </button>
      ) : (
        <div className="bg-zinc-900/60 border border-zinc-800 rounded-xl p-3 mb-4 space-y-2">
          <input
            type="text"
            value={newEngineName}
            onChange={(e) => setNewEngineName(e.target.value)}
            placeholder="Profile name"
            maxLength={48}
            autoFocus
            className="w-full px-3 py-2 bg-zinc-800 border border-zinc-700 rounded-lg text-sm text-white placeholder-zinc-500 focus:outline-none focus:border-violet-400/60"
            onKeyDown={(e) => {
              if (e.key === 'Enter') handleCreateEngine();
              if (e.key === 'Escape') setShowNewEngine(false);
            }}
          />
          <input
            type="text"
            value={newEngineSubtitle}
            onChange={(e) => setNewEngineSubtitle(e.target.value)}
            placeholder="Subtitle (optional)"
            maxLength={32}
            className="w-full px-3 py-2 bg-zinc-800 border border-zinc-700 rounded-lg text-sm text-white placeholder-zinc-500 focus:outline-none focus:border-violet-400/60"
            onKeyDown={(e) => {
              if (e.key === 'Enter') handleCreateEngine();
              if (e.key === 'Escape') setShowNewEngine(false);
            }}
          />
          <div className="flex gap-2 justify-end">
            <button
              onClick={() => setShowNewEngine(false)}
              className="px-3 py-1.5 text-xs text-zinc-400 hover:text-zinc-200"
            >
              Cancel
            </button>
            <Button
              size="sm"
              onClick={handleCreateEngine}
              disabled={!newEngineName.trim()}
            >
              Create
            </Button>
          </div>
        </div>
      )}

      {/* User profiles for the active engine */}
      {activeEngineProfileId && (
        <>
          <h4 className="text-xs font-semibold text-zinc-300 mb-2 flex items-center gap-1.5 mt-4">
            <User size={12} className="text-amber-400" />
            User Profiles
            <span className="text-zinc-500 font-normal ml-1">
              (in {engineProfiles.find((p) => p.id === activeEngineProfileId)?.name ?? 'active profile'})
            </span>
          </h4>

          <div className="space-y-1.5 mb-3">
            {userProfiles.map((up) => (
              <div
                key={up.id}
                className="flex items-center gap-3 px-3 py-2 rounded-lg border border-zinc-800 bg-zinc-900/40"
              >
                <div className="w-6 h-6 rounded-full bg-gradient-to-br from-amber-400 to-amber-600 flex items-center justify-center shrink-0">
                  <User size={12} className="text-amber-950" />
                </div>
                <span className="text-xs text-zinc-200 flex-1 truncate">{up.name}</span>
                {up.is_default && (
                  <span className="text-[10px] text-amber-400/70 uppercase tracking-widest">
                    Default
                  </span>
                )}
                {userProfiles.length > 1 && (
                  <button
                    onClick={() => handleDeleteUser(up.id)}
                    disabled={deletingId === up.id}
                    className="text-zinc-600 hover:text-red-400 transition-colors p-1"
                    title="Delete user"
                  >
                    {deletingId === up.id ? (
                      <Loader2 size={11} className="animate-spin" />
                    ) : (
                      <Trash2 size={11} />
                    )}
                  </button>
                )}
              </div>
            ))}
          </div>

          {!showNewUser ? (
            <button
              onClick={() => setShowNewUser(true)}
              className="flex items-center gap-2 text-xs text-amber-400 hover:text-amber-300"
            >
              <Plus size={13} />
              New user
            </button>
          ) : (
            <div className="bg-zinc-900/60 border border-zinc-800 rounded-xl p-3 space-y-2">
              <input
                type="text"
                value={newUserName}
                onChange={(e) => setNewUserName(e.target.value)}
                placeholder="User name"
                maxLength={32}
                autoFocus
                className="w-full px-3 py-2 bg-zinc-800 border border-zinc-700 rounded-lg text-sm text-white placeholder-zinc-500 focus:outline-none focus:border-violet-400/60"
                onKeyDown={(e) => {
                  if (e.key === 'Enter') handleCreateUser();
                  if (e.key === 'Escape') setShowNewUser(false);
                }}
              />
              <div className="flex gap-2 justify-end">
                <button
                  onClick={() => setShowNewUser(false)}
                  className="px-3 py-1.5 text-xs text-zinc-400 hover:text-zinc-200"
                >
                  Cancel
                </button>
                <Button
                  size="sm"
                  onClick={handleCreateUser}
                  disabled={!newUserName.trim()}
                >
                  Create
                </Button>
              </div>
            </div>
          )}
        </>
      )}

      {error && (
        <div className="mt-3 bg-red-900/30 border border-red-700/50 rounded-lg px-3 py-2 text-xs text-red-300">
          {error}
        </div>
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------
// Live Gamepad API monitor — polls navigator.getGamepads() so the user can
// see exactly what the browser/WebView reports in real-time. Useful for
// diagnosing multi-controller and DS4Windows virtual gamepad issues.
// ---------------------------------------------------------------------------

interface LiveGamepadInfo {
  index: number;
  id: string;
  mapping: string;
  buttons: number;
  axes: number;
  connected: boolean;
  timestamp: number;
}

function LiveGamepadMonitor() {
  const [gamepads, setGamepads] = useState<LiveGamepadInfo[]>([]);
  const [polling, setPolling] = useState(false);
  const rafRef = useRef<number>(0);

  const startPolling = useCallback(() => {
    setPolling(true);
    const poll = () => {
      const raw = navigator.getGamepads();
      const list: LiveGamepadInfo[] = [];
      for (let i = 0; i < raw.length; i++) {
        const gp = raw[i];
        if (gp) {
          list.push({
            index: gp.index,
            id: gp.id,
            mapping: gp.mapping || 'none',
            buttons: gp.buttons.length,
            axes: gp.axes.length,
            connected: gp.connected,
            timestamp: gp.timestamp,
          });
        }
      }
      setGamepads(list);
      rafRef.current = requestAnimationFrame(poll);
    };
    rafRef.current = requestAnimationFrame(poll);
  }, []);

  const stopPolling = useCallback(() => {
    cancelAnimationFrame(rafRef.current);
    setPolling(false);
  }, []);

  useEffect(() => {
    return () => cancelAnimationFrame(rafRef.current);
  }, []);

  return (
    <div className="mt-4">
      <div className="flex items-center justify-between mb-1.5">
        <span className="text-xs font-medium text-zinc-400 uppercase tracking-wide">
          Live Gamepad Monitor
        </span>
        <button
          onClick={polling ? stopPolling : startPolling}
          className="flex items-center gap-1 text-[11px] text-violet-400 hover:text-violet-300"
        >
          {polling ? (
            <>
              <Loader2 size={11} className="animate-spin" />
              Stop
            </>
          ) : (
            <>
              <Activity size={11} />
              Start Monitor
            </>
          )}
        </button>
      </div>

      {!polling && gamepads.length === 0 && (
        <p className="text-[10px] text-zinc-500">
          Click &quot;Start Monitor&quot; to poll the browser Gamepad API in real-time.
        </p>
      )}

      {polling && gamepads.length === 0 && (
        <div className="px-4 py-3 text-xs text-zinc-500 border border-zinc-800 rounded-xl">
          No gamepads detected by the browser. Press a button on your controller to wake it up.
        </div>
      )}

      {gamepads.length > 0 && (
        <div className="border border-zinc-800 rounded-xl overflow-hidden">
          <div className="px-3 py-1.5 bg-zinc-900/60 border-b border-zinc-800 flex items-center justify-between">
            <span className="text-[10px] font-semibold text-emerald-400">
              {gamepads.length} controller{gamepads.length !== 1 ? 's' : ''} active
            </span>
            {polling && (
              <span className="text-[10px] text-zinc-600">Polling live</span>
            )}
          </div>
          <ul>
            {gamepads.map((gp) => (
              <li
                key={gp.index}
                className="px-3 py-2 border-b border-zinc-900 last:border-b-0"
              >
                <div className="flex items-center gap-2 mb-0.5">
                  <span className={[
                    'w-1.5 h-1.5 rounded-full shrink-0',
                    gp.connected ? 'bg-emerald-400' : 'bg-red-400',
                  ].join(' ')} />
                  <span className="text-xs text-zinc-200 font-medium truncate flex-1">
                    #{gp.index}: {gp.id}
                  </span>
                </div>
                <div className="flex gap-3 text-[10px] text-zinc-500 ml-3.5">
                  <span>Mapping: <span className="text-zinc-400">{gp.mapping || '—'}</span></span>
                  <span>Buttons: <span className="text-zinc-400">{gp.buttons}</span></span>
                  <span>Axes: <span className="text-zinc-400">{gp.axes}</span></span>
                </div>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}

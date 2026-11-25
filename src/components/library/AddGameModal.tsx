import { useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { FolderOpen, Search, Loader, Check, ChevronDown, ChevronUp, WifiOff, Gamepad2, Monitor } from 'lucide-react';
import type { CreateGameRequest, EmulatorProfile, MetadataSearchResult } from '../../types';
import { api } from '../../api';
import { useLibraryStore } from '../../store';
import { useOnline } from '../../hooks/useOnline';
import { Modal } from '../ui/Modal';
import { Input } from '../ui/Input';
import { Button } from '../ui/Button';
import { ProviderSelect } from './ProviderSelect';
import { CoverThumb } from './CoverThumb';
import { EmulatorProfileSelect } from './EmulatorProfileSelect';

interface AddGameModalProps {
  open: boolean;
  onClose: () => void;
}

const PLATFORMS = ['PC', 'PlayStation', 'Xbox', 'Nintendo Switch', 'Other'];

export function AddGameModal({ open: isOpen, onClose }: AddGameModalProps) {
  const { loadGames } = useLibraryStore();
  const online = useOnline();
  const [form, setForm] = useState<Partial<CreateGameRequest>>({ platform: 'PC' });
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [emulatorMode, setEmulatorMode] = useState(false);
  const [romPath, setRomPath] = useState('');
  const [emulatorProfileId, setEmulatorProfileId] = useState('');

  // Metadata identification state
  const [identifyOpen, setIdentifyOpen] = useState(false);
  const [identifyProvider, setIdentifyProvider] = useState('steam');
  const [identifyQuery, setIdentifyQuery] = useState('');
  const [identifyResults, setIdentifyResults] = useState<MetadataSearchResult[]>([]);
  const [identifyLoading, setIdentifyLoading] = useState(false);
  const [identifyError, setIdentifyError] = useState('');
  const [appliedId, setAppliedId] = useState<string | null>(null);

  const setField = (key: keyof CreateGameRequest, value: string) =>
    setForm((f) => ({ ...f, [key]: value }));

  const pickExe = async () => {
    const path = await open({
      multiple: false,
      filters: [{ name: 'Executable', extensions: ['exe', 'sh', 'bat', 'cmd', 'app'] }],
    });
    if (typeof path === 'string') setField('executable_path', path);
  };

  const pickDir = async (field: 'working_directory' | 'install_directory') => {
    const path = await open({ directory: true, multiple: false });
    if (typeof path === 'string') setField(field, path);
  };

  // Open the identify panel and pre-populate the query from the title
  const handleOpenIdentify = () => {
    if (!identifyOpen) {
      setIdentifyQuery(form.title ?? '');
      setIdentifyResults([]);
      setIdentifyError('');
    }
    setIdentifyOpen((v) => !v);
  };

  const handleIdentifySearch = async () => {
    const q = identifyQuery.trim();
    if (!q) return;
    setIdentifyLoading(true);
    setIdentifyError('');
    setIdentifyResults([]);
    try {
      const results = await api.metadata.search(q, identifyProvider);
      if (results.length === 0) setIdentifyError('No results found');
      else setIdentifyResults(results);
    } catch (e: unknown) {
      setIdentifyError(e instanceof Error ? e.message : String(e));
    } finally {
      setIdentifyLoading(false);
    }
  };

  // Apply a metadata result to the form fields
  const handleApplyResult = (result: MetadataSearchResult) => {
    setAppliedId(result.external_id);
    setForm((f) => ({
      ...f,
      title: result.title,
      // Description and genres will be filled in when metadata is applied to the game after save
    }));
    // Store the external_id to auto-apply metadata right after game creation
    sessionStorage.setItem('pending_metadata_id', result.external_id);
    sessionStorage.setItem('pending_metadata_provider', result.provider);
  };

  const pickRom = async () => {
    const path = await open({ multiple: false });
    if (typeof path === 'string') setRomPath(path);
  };

  const handleSubmit = async () => {
    if (!form.title?.trim()) {
      setError('Title is required');
      return;
    }
    if (emulatorMode) {
      if (!romPath.trim()) { setError('ROM path is required for emulated games'); return; }
      if (!emulatorProfileId) { setError('Select an emulator profile'); return; }
    } else if (!form.executable_path?.trim()) {
      setError('Executable path is required');
      return;
    }
    setError('');
    setSaving(true);
    try {
      const game = await api.games.create({
        title: form.title!,
        description: form.description,
        executable_path: emulatorMode ? '' : form.executable_path!,
        launch_arguments: emulatorMode ? undefined : form.launch_arguments,
        working_directory: emulatorMode ? undefined : form.working_directory,
        install_directory: emulatorMode ? undefined : form.install_directory,
        platform: form.platform ?? 'PC',
        genres: form.genres,
        notes: form.notes,
        emulator_profile_id: emulatorMode ? emulatorProfileId : undefined,
        rom_path: emulatorMode ? romPath : undefined,
      });

      // Auto-apply metadata if the user identified the game
      const pendingId = sessionStorage.getItem('pending_metadata_id');
      const pendingProvider = sessionStorage.getItem('pending_metadata_provider');
      if (pendingId && pendingProvider) {
        sessionStorage.removeItem('pending_metadata_id');
        sessionStorage.removeItem('pending_metadata_provider');
        try {
          await api.metadata.apply(game.id, pendingProvider, pendingId);
        } catch {
          // Non-fatal; game was created, metadata just didn't pull
        }
      }

      await loadGames();
      onClose();
      // Reset form
      setForm({ platform: 'PC' });
      setIdentifyOpen(false);
      setIdentifyResults([]);
      setAppliedId(null);
      setEmulatorMode(false);
      setRomPath('');
      setEmulatorProfileId('');
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal open={isOpen} onClose={onClose} title="Add Game" size="lg">
      <div className="space-y-4">
        {/* Title + identify button */}
        <div>
          <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
            Title *
          </label>
          <div className="flex gap-2">
            <input
              className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-2 focus:ring-violet-500/70"
              placeholder="Game title"
              value={form.title ?? ''}
              onChange={(e) => setField('title', e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && form.title?.trim()) {
                  setIdentifyQuery(form.title);
                  setIdentifyOpen(true);
                  handleIdentifySearch();
                }
              }}
            />
            <Button
              variant={identifyOpen ? 'primary' : 'secondary'}
              size="sm"
              onClick={handleOpenIdentify}
              title="Identify game on RAWG.io"
            >
              <Search size={14} />
              Identify
              {identifyOpen ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
            </Button>
          </div>
        </div>

        {/* Inline identification panel */}
        {identifyOpen && (
          <div className="bg-zinc-800/50 border border-zinc-700/60 rounded-xl p-3 space-y-3">
            <p className="text-xs text-zinc-400">
              Selecting a result auto-fills the title and applies metadata after saving.
            </p>
            {!online && (
              <div className="flex items-start gap-2 bg-amber-950/30 border border-amber-800/50 rounded-lg px-2 py-1.5 text-xs text-amber-200">
                <WifiOff size={12} className="shrink-0 mt-0.5" />
                <span>Offline — you can still add the game now and identify it later.</span>
              </div>
            )}
            <ProviderSelect value={identifyProvider} onChange={setIdentifyProvider} />
            <div className="flex gap-2">
              <input
                className="flex-1 rounded-lg bg-zinc-900 border border-zinc-600 px-3 py-1.5 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-2 focus:ring-violet-500/70"
                placeholder={
                  identifyProvider === 'steam'
                    ? 'Game name or Steam store URL…'
                    : 'Search by game name…'
                }
                value={identifyQuery}
                onChange={(e) => setIdentifyQuery(e.target.value)}
                onKeyDown={(e) => e.key === 'Enter' && handleIdentifySearch()}
              />
              <Button size="sm" onClick={handleIdentifySearch} disabled={identifyLoading}>
                {identifyLoading ? <Loader size={14} className="animate-spin" /> : <Search size={14} />}
                Search
              </Button>
            </div>

            {identifyError && <p className="text-xs text-red-400">{identifyError}</p>}

            {identifyResults.length > 0 && (
              <ul className="space-y-1.5 max-h-52 overflow-y-auto">
                {identifyResults.map((r) => {
                  const isApplied = appliedId === r.external_id;
                  return (
                    <li
                      key={r.external_id}
                      onClick={() => !isApplied && handleApplyResult(r)}
                      className={`
                        flex items-center gap-3 rounded-lg px-3 py-2 cursor-pointer transition-colors
                        ${isApplied
                          ? 'bg-violet-600/20 border border-violet-600/50'
                          : 'bg-zinc-900/60 border border-zinc-700/40 hover:bg-zinc-700/50'}
                      `}
                    >
                      <CoverThumb
                        src={r.cover_url}
                        fallbacks={r.cover_url_fallbacks}
                        title={r.title}
                        className="w-8 h-11 rounded shrink-0"
                      />
                      
                      <div className="flex-1 min-w-0">
                        <p className="text-sm font-medium text-zinc-100 truncate">{r.title}</p>
                        <p className="text-xs text-zinc-500">
                          {r.release_year ?? 'Unknown year'} · {r.provider.toUpperCase()}
                        </p>
                      </div>
                      {isApplied && (
                        <Check size={15} className="text-violet-400 shrink-0" />
                      )}
                    </li>
                  );
                })}
              </ul>
            )}

            {appliedId && (
              <p className="text-xs text-violet-400 flex items-center gap-1">
                <Check size={12} />
                Metadata will be fetched automatically when you save.
              </p>
            )}
          </div>
        )}

        {/* Launch type toggle */}
        <div className="flex gap-2">
          <button
            onClick={() => setEmulatorMode(false)}
            className={`flex-1 flex items-center justify-center gap-1.5 py-2 rounded-lg text-xs font-semibold border transition-colors ${
              !emulatorMode
                ? 'bg-violet-600/20 border-violet-600/50 text-violet-300'
                : 'border-zinc-700/50 text-zinc-400 hover:text-zinc-200'
            }`}
          >
            <Monitor size={13} /> Native (PC)
          </button>
          <button
            onClick={() => setEmulatorMode(true)}
            className={`flex-1 flex items-center justify-center gap-1.5 py-2 rounded-lg text-xs font-semibold border transition-colors ${
              emulatorMode
                ? 'bg-violet-600/20 border-violet-600/50 text-violet-300'
                : 'border-zinc-700/50 text-zinc-400 hover:text-zinc-200'
            }`}
          >
            <Gamepad2 size={13} /> Emulated
          </button>
        </div>

        {emulatorMode ? (
          <>
            <EmulatorProfileSelect
              value={emulatorProfileId}
              onChange={(id, _profile: EmulatorProfile | null) => setEmulatorProfileId(id)}
            />
            <div>
              <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
                ROM / Disc Image *
              </label>
              <div className="flex gap-2">
                <input
                  className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 font-mono focus:outline-none focus:ring-2 focus:ring-violet-500/70"
                  placeholder="Path to ROM or disc image"
                  value={romPath}
                  onChange={(e) => setRomPath(e.target.value)}
                />
                <Button variant="secondary" size="sm" onClick={pickRom}>
                  <FolderOpen size={15} />
                </Button>
              </div>
            </div>
          </>
        ) : (
          <>
            {/* Executable path */}
            <div>
              <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
                Executable *
              </label>
              <div className="flex gap-2">
                <input
                  className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-2 focus:ring-violet-500/70 font-mono"
                  placeholder="Path to executable"
                  value={form.executable_path ?? ''}
                  onChange={(e) => setField('executable_path', e.target.value)}
                />
                <Button variant="secondary" size="sm" onClick={pickExe}>
                  <FolderOpen size={15} />
                </Button>
              </div>
            </div>

            <Input
              label="Launch Arguments"
              placeholder="e.g. --fullscreen --width=1920"
              value={form.launch_arguments ?? ''}
              onChange={(e) => setField('launch_arguments', e.target.value)}
            />
          </>
        )}

        {/* Working directory */}
        <div>
          <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
            Working Directory
          </label>
          <div className="flex gap-2">
            <input
              className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-2 focus:ring-violet-500/70 font-mono"
              placeholder="Optional working directory"
              value={form.working_directory ?? ''}
              onChange={(e) => setField('working_directory', e.target.value)}
            />
            <Button variant="secondary" size="sm" onClick={() => pickDir('working_directory')}>
              <FolderOpen size={15} />
            </Button>
          </div>
        </div>

        {/* Platform */}
        <div>
          <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
            Platform
          </label>
          <select
            className="w-full rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 focus:outline-none focus:ring-2 focus:ring-violet-500/70"
            value={form.platform ?? 'PC'}
            onChange={(e) => setField('platform', e.target.value)}
          >
            {PLATFORMS.map((p) => (
              <option key={p} value={p}>
                {p}
              </option>
            ))}
          </select>
        </div>

        <div>
          <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
            Description
          </label>
          <textarea
            className="w-full rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-2 focus:ring-violet-500/70 resize-none"
            placeholder="Optional description"
            rows={3}
            value={form.description ?? ''}
            onChange={(e) => setField('description', e.target.value)}
          />
        </div>

        {error && <p className="text-sm text-red-400">{error}</p>}

        <div className="flex gap-3 pt-2">
          <Button className="flex-1 justify-center" onClick={handleSubmit} disabled={saving}>
            {saving ? 'Adding…' : appliedId ? 'Add Game + Fetch Metadata' : 'Add Game'}
          </Button>
          <Button variant="secondary" onClick={onClose}>
            Cancel
          </Button>
        </div>
      </div>
    </Modal>
  );
}

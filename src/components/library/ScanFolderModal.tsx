import { useEffect, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import {
  FolderOpen,
  Search,
  Loader,
  Check,
  Gamepad2,
  Monitor,
  Disc,
  ChevronDown,
  ChevronUp,
} from 'lucide-react';
import type {
  EmulatorProfile,
  EmulatorScanResult,
  ExecutableScanResult,
  Platform,
  RomScanResult,
} from '../../types';
import { api } from '../../api';
import { useLibraryStore } from '../../store';
import { Modal } from '../ui/Modal';
import { Button } from '../ui/Button';

type Tab = 'roms' | 'emulators' | 'executables';

interface ScanFolderModalProps {
  open: boolean;
  onClose: () => void;
}

export function ScanFolderModal({ open: isOpen, onClose }: ScanFolderModalProps) {
  const { loadGames } = useLibraryStore();
  const [tab, setTab] = useState<Tab>('roms');

  return (
    <Modal open={isOpen} onClose={onClose} title="Scan Folder" size="lg">
      <div className="space-y-4">
        {/* Tab selector */}
        <div className="flex gap-1 bg-zinc-900/60 rounded-lg p-1">
          {(['roms', 'emulators', 'executables'] as Tab[]).map((t) => (
            <button
              key={t}
              onClick={() => setTab(t)}
              className={`flex-1 flex items-center justify-center gap-1.5 px-3 py-1.5 rounded-md text-xs font-semibold uppercase tracking-wider transition-colors ${
                tab === t
                  ? 'bg-violet-600 text-white'
                  : 'text-zinc-400 hover:text-zinc-200'
              }`}
            >
              {t === 'roms' && <Disc size={13} />}
              {t === 'emulators' && <Gamepad2 size={13} />}
              {t === 'executables' && <Monitor size={13} />}
              {t === 'roms' ? 'ROMs' : t === 'emulators' ? 'Emulators' : 'Executables'}
            </button>
          ))}
        </div>

        {tab === 'roms' && <RomScanTab onImported={() => { loadGames(); onClose(); }} />}
        {tab === 'emulators' && <EmulatorScanTab />}
        {tab === 'executables' && <ExecutableScanTab onImported={() => { loadGames(); onClose(); }} />}
      </div>
    </Modal>
  );
}

// ---------------------------------------------------------------------------
// ROM Scan Tab
// ---------------------------------------------------------------------------

function RomScanTab({ onImported }: { onImported: () => void }) {
  const [folder, setFolder] = useState('');
  const [platformId, setPlatformId] = useState('');
  const [profileId, setProfileId] = useState('');
  const [platforms, setPlatforms] = useState<Platform[]>([]);
  const [profiles, setProfiles] = useState<EmulatorProfile[]>([]);
  const [results, setResults] = useState<RomScanResult[]>([]);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [scanning, setScanning] = useState(false);
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    api.emulators.listPlatforms().then(setPlatforms).catch(() => {});
  }, []);

  // Load profiles for the chosen platform (from all emulators).
  useEffect(() => {
    if (!platformId) { setProfiles([]); setProfileId(''); return; }
    (async () => {
      const ems = await api.emulators.list().catch(() => []);
      const all: EmulatorProfile[] = [];
      for (const em of ems) {
        const ps = await api.emulators.listProfiles(em.id).catch(() => []);
        all.push(...ps.filter((p) => p.platforms.includes(platformId)));
      }
      setProfiles(all);
      setProfileId(all[0]?.id ?? '');
    })();
  }, [platformId]);

  const pickFolder = async () => {
    const p = await open({ directory: true, multiple: false });
    if (typeof p === 'string') setFolder(p);
  };

  const handleScan = async () => {
    if (!folder || !platformId) { setError('Pick a folder and platform first'); return; }
    setError('');
    setScanning(true);
    try {
      const found = await api.scan.roms(folder, platformId);
      setResults(found);
      setSelected(new Set(found.map((r) => r.path)));
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setScanning(false);
    }
  };

  const handleImport = async () => {
    if (!profileId) { setError('Select an emulator profile to link these ROMs to'); return; }
    setImporting(true);
    try {
      const items = results.filter((r) => selected.has(r.path)).map((r) => ({
        title: r.title,
        rom_path: r.path,
        platform_id: r.platform_id,
        emulator_profile_id: profileId,
      }));
      await api.scan.importRoms(items);
      onImported();
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setImporting(false);
    }
  };

  const toggleAll = () => {
    if (selected.size === results.length) {
      setSelected(new Set());
    } else {
      setSelected(new Set(results.map((r) => r.path)));
    }
  };

  return (
    <div className="space-y-3">
      <div className="flex gap-2">
        <input
          className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 font-mono focus:outline-none focus:ring-2 focus:ring-violet-500/70"
          placeholder="ROM folder path"
          value={folder}
          onChange={(e) => setFolder(e.target.value)}
        />
        <Button variant="secondary" size="sm" onClick={pickFolder}>
          <FolderOpen size={15} />
        </Button>
      </div>

      <select
        className="w-full rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 focus:outline-none focus:ring-2 focus:ring-violet-500/70"
        value={platformId}
        onChange={(e) => setPlatformId(e.target.value)}
      >
        <option value="">— Select platform —</option>
        {platforms.map((p) => (
          <option key={p.id} value={p.id}>{p.name}</option>
        ))}
      </select>

      {profiles.length > 0 && (
        <select
          className="w-full rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 focus:outline-none focus:ring-2 focus:ring-violet-500/70"
          value={profileId}
          onChange={(e) => setProfileId(e.target.value)}
        >
          <option value="">— Emulator profile (required to launch) —</option>
          {profiles.map((p) => (
            <option key={p.id} value={p.id}>{p.name}</option>
          ))}
        </select>
      )}

      {error && <p className="text-xs text-red-400">{error}</p>}

      <Button onClick={handleScan} disabled={scanning || !folder || !platformId} className="w-full justify-center">
        {scanning ? <Loader size={14} className="animate-spin" /> : <Search size={14} />}
        {scanning ? 'Scanning…' : 'Scan for ROMs'}
      </Button>

      {results.length > 0 && (
        <>
          <div className="flex items-center justify-between text-xs text-zinc-400">
            <span>{results.length} ROMs found · {selected.size} selected</span>
            <button onClick={toggleAll} className="text-violet-400 hover:text-violet-300">
              {selected.size === results.length ? 'Deselect all' : 'Select all'}
            </button>
          </div>
          <ul className="max-h-52 overflow-y-auto space-y-1 border border-zinc-700/40 rounded-lg p-2">
            {results.map((r) => {
              const isSelected = selected.has(r.path);
              return (
                <li
                  key={r.path}
                  onClick={() =>
                    setSelected((s) => {
                      const next = new Set(s);
                      if (next.has(r.path)) next.delete(r.path);
                      else next.add(r.path);
                      return next;
                    })
                  }
                  className={`flex items-center gap-2 px-2 py-1.5 rounded-md cursor-pointer text-xs ${
                    isSelected
                      ? 'bg-violet-600/20 text-violet-200'
                      : 'text-zinc-300 hover:bg-zinc-800'
                  }`}
                >
                  <span className={`w-4 h-4 rounded border flex items-center justify-center shrink-0 ${isSelected ? 'bg-violet-600 border-violet-500' : 'border-zinc-600'}`}>
                    {isSelected && <Check size={10} className="text-white" />}
                  </span>
                  <span className="truncate flex-1">{r.title}</span>
                  <span className="text-zinc-600">.{r.extension}</span>
                </li>
              );
            })}
          </ul>
          <Button
            onClick={handleImport}
            disabled={importing || selected.size === 0 || !profileId}
            className="w-full justify-center"
          >
            {importing ? <Loader size={14} className="animate-spin" /> : <Check size={14} />}
            Import {selected.size} ROM{selected.size !== 1 ? 's' : ''}
          </Button>
        </>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Emulator auto-detection tab
// ---------------------------------------------------------------------------

function EmulatorScanTab() {
  const [extraRoot, setExtraRoot] = useState('');
  const [results, setResults] = useState<EmulatorScanResult[]>([]);
  const [scanning, setScanning] = useState(false);
  const [adding, setAdding] = useState<string | null>(null);
  const [done, setDone] = useState<Set<string>>(new Set());
  const [error, setError] = useState('');
  const [expanded, setExpanded] = useState<string | null>(null);

  const pickDir = async () => {
    const p = await open({ directory: true, multiple: false });
    if (typeof p === 'string') setExtraRoot(p);
  };

  const handleScan = async () => {
    setError('');
    setScanning(true);
    try {
      const found = await api.scan.forEmulators(extraRoot ? [extraRoot] : []);
      setResults(found);
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setScanning(false);
    }
  };

  const handleAdd = async (r: EmulatorScanResult) => {
    const key = `${r.definition_id}::${r.install_dir}::${r.profile_id}`;
    setAdding(key);
    try {
      const em = await api.emulators.create({
        definition_id: r.definition_id,
        name: r.emulator_name,
        install_dir: r.install_dir,
      });
      // Fetch the definitions to get the full profile info.
      const defs = await api.emulators.listDefinitions().catch(() => []);
      const def = defs.find((d) => d.id === r.definition_id);
      const dp = def?.profiles.find((p) => p.id === r.profile_id);
      if (dp) {
        await api.emulators.createProfile({
          emulator_id: em.id,
          kind: 'builtin',
          built_in_profile_id: dp.id,
          name: dp.name,
          executable_path: undefined,
          arguments_template: dp.startup_arguments,
          working_directory: undefined,
          platforms: dp.platforms,
        }).catch(() => {});
      }
      setDone((s) => new Set([...s, key]));
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setAdding(null);
    }
  };

  return (
    <div className="space-y-3">
      <p className="text-xs text-zinc-400">
        Searches common install locations (Program Files, etc.) for installed emulators.
        Optionally add an extra folder to search.
      </p>
      <div className="flex gap-2">
        <input
          className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 font-mono focus:outline-none focus:ring-2 focus:ring-violet-500/70"
          placeholder="Extra search root (optional)"
          value={extraRoot}
          onChange={(e) => setExtraRoot(e.target.value)}
        />
        <Button variant="secondary" size="sm" onClick={pickDir}>
          <FolderOpen size={15} />
        </Button>
      </div>

      {error && <p className="text-xs text-red-400">{error}</p>}

      <Button onClick={handleScan} disabled={scanning} className="w-full justify-center">
        {scanning ? <Loader size={14} className="animate-spin" /> : <Search size={14} />}
        {scanning ? 'Scanning…' : 'Auto-detect Emulators'}
      </Button>

      {results.length === 0 && !scanning && (
        <p className="text-xs text-zinc-500 text-center">No results yet.</p>
      )}

      {results.length > 0 && (
        <ul className="space-y-2 max-h-80 overflow-y-auto">
          {results.map((r) => {
            const key = `${r.definition_id}::${r.install_dir}::${r.profile_id}`;
            const isDone = done.has(key);
            const isAdding = adding === key;
            return (
              <li key={key} className="rounded-xl border border-zinc-700/40 bg-zinc-900/50 overflow-hidden">
                <div className="flex items-center gap-3 px-3 py-2">
                  <Gamepad2 size={15} className="text-violet-400 shrink-0" />
                  <div className="flex-1 min-w-0">
                    <p className="text-sm font-medium text-zinc-100 truncate">{r.emulator_name}</p>
                    <p className="text-xs text-zinc-500 truncate">{r.profile_name}</p>
                  </div>
                  <button
                    onClick={() => setExpanded(expanded === key ? null : key)}
                    className="p-1 text-zinc-500 hover:text-zinc-300"
                  >
                    {expanded === key ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
                  </button>
                  {isDone ? (
                    <span className="flex items-center gap-1 text-xs text-emerald-400">
                      <Check size={13} /> Added
                    </span>
                  ) : (
                    <Button size="sm" onClick={() => handleAdd(r)} disabled={isAdding}>
                      {isAdding ? <Loader size={12} className="animate-spin" /> : <Plus size={12} />}
                      Add
                    </Button>
                  )}
                </div>
                {expanded === key && (
                  <div className="border-t border-zinc-700/40 px-3 py-2 text-xs font-mono text-zinc-400">
                    {r.install_dir}
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

function Plus({ size }: { size: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2.5} strokeLinecap="round">
      <line x1="12" y1="5" x2="12" y2="19" />
      <line x1="5" y1="12" x2="19" y2="12" />
    </svg>
  );
}

// ---------------------------------------------------------------------------
// Executable scan tab
// ---------------------------------------------------------------------------

function ExecutableScanTab({ onImported }: { onImported: () => void }) {
  const [folder, setFolder] = useState('');
  const [results, setResults] = useState<ExecutableScanResult[]>([]);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [scanning, setScanning] = useState(false);
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState('');

  const pickFolder = async () => {
    const p = await open({ directory: true, multiple: false });
    if (typeof p === 'string') setFolder(p);
  };

  const handleScan = async () => {
    if (!folder) { setError('Pick a folder first'); return; }
    setError('');
    setScanning(true);
    try {
      const found = await api.scan.executables(folder);
      setResults(found);
      setSelected(new Set(found.map((r) => r.path)));
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setScanning(false);
    }
  };

  const handleImport = async () => {
    setImporting(true);
    try {
      const items = results.filter((r) => selected.has(r.path)).map((r) => ({
        title: r.title,
        executable_path: r.path,
        platform: 'PC',
      }));
      await api.scan.importExecutables(items);
      onImported();
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setImporting(false);
    }
  };

  const toggleAll = () => {
    if (selected.size === results.length) setSelected(new Set());
    else setSelected(new Set(results.map((r) => r.path)));
  };

  return (
    <div className="space-y-3">
      <p className="text-xs text-zinc-400">
        Scan a folder for .exe, .bat, .sh, and other launchable files to bulk-add them to your library.
      </p>
      <div className="flex gap-2">
        <input
          className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 font-mono focus:outline-none focus:ring-2 focus:ring-violet-500/70"
          placeholder="Folder to scan"
          value={folder}
          onChange={(e) => setFolder(e.target.value)}
        />
        <Button variant="secondary" size="sm" onClick={pickFolder}>
          <FolderOpen size={15} />
        </Button>
      </div>

      {error && <p className="text-xs text-red-400">{error}</p>}

      <Button onClick={handleScan} disabled={scanning || !folder} className="w-full justify-center">
        {scanning ? <Loader size={14} className="animate-spin" /> : <Search size={14} />}
        {scanning ? 'Scanning…' : 'Scan for Executables'}
      </Button>

      {results.length > 0 && (
        <>
          <div className="flex items-center justify-between text-xs text-zinc-400">
            <span>{results.length} files found · {selected.size} selected</span>
            <button onClick={toggleAll} className="text-violet-400 hover:text-violet-300">
              {selected.size === results.length ? 'Deselect all' : 'Select all'}
            </button>
          </div>
          <ul className="max-h-52 overflow-y-auto space-y-1 border border-zinc-700/40 rounded-lg p-2">
            {results.map((r) => {
              const isSelected = selected.has(r.path);
              return (
                <li
                  key={r.path}
                  onClick={() =>
                    setSelected((s) => {
                      const next = new Set(s);
                      if (next.has(r.path)) next.delete(r.path);
                      else next.add(r.path);
                      return next;
                    })
                  }
                  className={`flex items-center gap-2 px-2 py-1.5 rounded-md cursor-pointer text-xs ${
                    isSelected ? 'bg-violet-600/20 text-violet-200' : 'text-zinc-300 hover:bg-zinc-800'
                  }`}
                >
                  <span className={`w-4 h-4 rounded border flex items-center justify-center shrink-0 ${isSelected ? 'bg-violet-600 border-violet-500' : 'border-zinc-600'}`}>
                    {isSelected && <Check size={10} className="text-white" />}
                  </span>
                  <span className="truncate flex-1">{r.title}</span>
                </li>
              );
            })}
          </ul>
          <Button
            onClick={handleImport}
            disabled={importing || selected.size === 0}
            className="w-full justify-center"
          >
            {importing ? <Loader size={14} className="animate-spin" /> : <Check size={14} />}
            Import {selected.size} game{selected.size !== 1 ? 's' : ''}
          </Button>
        </>
      )}
    </div>
  );
}

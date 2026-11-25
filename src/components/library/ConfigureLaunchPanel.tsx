import { useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { FolderOpen, Gamepad2, Monitor, Wand2 } from 'lucide-react';
import type { EmulatorProfile, Game } from '../../types';
import { api } from '../../api';
import { Button } from '../ui/Button';
import { EmulatorProfileSelect } from './EmulatorProfileSelect';

interface Props {
  game: Game;
  /** Candidate .exe files found in the game's folder, offered as quick picks. */
  suggestedExecutables?: string[];
  onSaved: (game: Game) => void;
}

/**
 * Inline "this game needs to be configured before it can launch" form. Shown
 * by `GameStorageSection` whenever a game has files on disk (storage
 * status "local") but no executable or emulator assigned — the normal state
 * right after a restore/marketplace-download whose folder had no (or an
 * unresolvable) `.xandstation-meta.json` sidecar.
 */
export function ConfigureLaunchPanel({ game, suggestedExecutables = [], onSaved }: Props) {
  const [emulatorMode, setEmulatorMode] = useState(false);
  const [exePath, setExePath] = useState(game.executable_path || suggestedExecutables[0] || '');
  const [romPath, setRomPath] = useState(game.rom_path ?? '');
  const [emulatorProfileId, setEmulatorProfileId] = useState(game.emulator_profile_id ?? '');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');

  const pickExe = async () => {
    const path = await open({
      multiple: false,
      defaultPath: game.install_directory || undefined,
      filters: [{ name: 'Executable', extensions: ['exe', 'sh', 'bat', 'cmd', 'app'] }],
    });
    if (typeof path === 'string') setExePath(path);
  };

  const pickRom = async () => {
    const path = await open({ multiple: false, defaultPath: game.install_directory || undefined });
    if (typeof path === 'string') setRomPath(path);
  };

  const handleSave = async () => {
    if (emulatorMode) {
      if (!romPath.trim()) { setError('ROM path is required'); return; }
      if (!emulatorProfileId) { setError('Select an emulator profile'); return; }
    } else if (!exePath.trim()) {
      setError('Executable path is required');
      return;
    }
    setError('');
    setSaving(true);
    try {
      const updated = await api.games.update(game.id, {
        executable_path: emulatorMode ? '' : exePath,
        emulator_profile_id: emulatorMode ? emulatorProfileId : '',
        rom_path: emulatorMode ? romPath : '',
      });
      if (updated) onSaved(updated);
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="mt-3 space-y-3 rounded-lg border border-amber-600/30 bg-amber-950/10 p-3">
      <p className="text-xs text-amber-200">
        This game's launch settings couldn't be determined automatically — point it at its
        executable (or an emulator + ROM) to finish setting it up.
      </p>

      <div className="flex gap-2">
        <button
          onClick={() => setEmulatorMode(false)}
          className={`flex-1 flex items-center justify-center gap-1.5 py-1.5 rounded-lg text-xs font-semibold border transition-colors ${
            !emulatorMode
              ? 'bg-violet-600/20 border-violet-600/50 text-violet-300'
              : 'border-zinc-700/50 text-zinc-400 hover:text-zinc-200'
          }`}
        >
          <Monitor size={13} /> Native (PC)
        </button>
        <button
          onClick={() => setEmulatorMode(true)}
          className={`flex-1 flex items-center justify-center gap-1.5 py-1.5 rounded-lg text-xs font-semibold border transition-colors ${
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
        <div>
          <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
            Executable *
          </label>
          <div className="flex gap-2">
            <input
              className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-2 focus:ring-violet-500/70 font-mono"
              placeholder="Path to executable"
              value={exePath}
              onChange={(e) => setExePath(e.target.value)}
            />
            <Button variant="secondary" size="sm" onClick={pickExe}>
              <FolderOpen size={15} />
            </Button>
          </div>
          {suggestedExecutables.length > 0 && (
            <div className="mt-1.5 flex flex-wrap gap-1.5">
              {suggestedExecutables.slice(0, 6).map((p) => (
                <button
                  key={p}
                  onClick={() => setExePath(p)}
                  className="flex items-center gap-1 rounded-md bg-zinc-800/70 px-2 py-1 text-[11px] text-zinc-300 hover:bg-zinc-700"
                  title={p}
                >
                  <Wand2 size={10} className="text-violet-400 shrink-0" />
                  {p.split(/[\\/]/).pop()}
                </button>
              ))}
            </div>
          )}
        </div>
      )}

      {error && <p className="text-xs text-red-400">{error}</p>}

      <Button size="sm" onClick={handleSave} disabled={saving} className="w-full justify-center">
        {saving ? 'Saving…' : 'Save Launch Configuration'}
      </Button>
    </div>
  );
}

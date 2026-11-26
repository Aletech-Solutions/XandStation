import { useEffect, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { FolderOpen, Gamepad2, Keyboard, Monitor } from 'lucide-react';
import type { ControllerOverride, ControllerSettings, EmulatorProfile, Game, UpdateGameRequest } from '../../types';
import { api } from '../../api';
import { useLibraryStore } from '../../store';
import { useInputStore } from '../../store/input';
import { Modal } from '../ui/Modal';
import { Input } from '../ui/Input';
import { Button } from '../ui/Button';
import { KeyMappingEditor } from './KeyMappingEditor';
import { GameStorageSection } from './GameStorageSection';
import { EmulatorProfileSelect } from './EmulatorProfileSelect';

interface EditGameModalProps {
  open: boolean;
  onClose: () => void;
  game: Game;
}

const PLATFORMS = ['PC', 'PlayStation', 'Xbox', 'Nintendo Switch', 'Other'];

const CONTROLLER_OVERRIDES: { value: ControllerOverride; label: string; hint: string }[] = [
  {
    value: 'default',
    label: 'Auto',
    hint: 'Follows your input device: Xbox passes through natively, PlayStation becomes a virtual Xbox 360 (or DS4Windows), keyboard gets no translation.',
  },
  {
    value: 'keymap',
    label: 'Key mapping',
    hint: 'For keyboard-only games: controller buttons (Xbox or PlayStation) are sent as keyboard keys. Configure the keys below.',
  },
  {
    value: 'always',
    label: 'Virtual Xbox 360',
    hint: 'Force the built-in virtual Xbox 360 pad for PlayStation/other pads, even if DS4Windows is your usual choice.',
  },
  {
    value: 'dinput',
    label: 'Virtual DualShock 4',
    hint: 'For old DirectInput-only games: an Xbox pad is presented as a DualShock 4 so triggers and buttons map correctly. PlayStation pads pass through.',
  },
  {
    value: 'ds4windows',
    label: 'DS4Windows',
    hint: 'Run DS4Windows for this game with a PlayStation pad (closed when the game exits). Tip: enable "Exclusive Mode" in your DS4Windows profile.',
  },
  {
    value: 'never',
    label: 'Raw input',
    hint: 'Never translate: the pad reaches the game untouched. Use for anti-cheat titles.',
  },
];

export function EditGameModal({ open: isOpen, onClose, game }: EditGameModalProps) {
  const { loadGames } = useLibraryStore();
  const [form, setForm] = useState<UpdateGameRequest>({});
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [ctrlGlobal, setCtrlGlobal] = useState<ControllerSettings>({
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
  const [showKeyMappingEditor, setShowKeyMappingEditor] = useState(false);
  const [emulatorMode, setEmulatorMode] = useState(false);
  const [romPath, setRomPath] = useState('');
  const [emulatorProfileId, setEmulatorProfileId] = useState('');

  // Reset the form to current game values whenever the modal opens
  useEffect(() => {
    if (isOpen) {
      setForm({
        title: game.title,
        description: game.description ?? '',
        executable_path: game.executable_path,
        launch_arguments: game.launch_arguments ?? '',
        working_directory: game.working_directory ?? '',
        install_directory: game.install_directory ?? '',
        platform: game.platform,
        controller_translation: game.controller_translation ?? null,
        controller_friendly: game.controller_friendly ?? null,
      });
      setEmulatorMode(!!game.emulator_profile_id);
      setRomPath(game.rom_path ?? '');
      setEmulatorProfileId(game.emulator_profile_id ?? '');
      setError('');
      api.controllers.getSettings().then(setCtrlGlobal).catch(console.error);
    }
  }, [isOpen, game]);

  const setField = <K extends keyof UpdateGameRequest>(key: K, value: UpdateGameRequest[K]) =>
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
      await api.games.update(game.id, {
        ...form,
        executable_path: emulatorMode ? '' : form.executable_path,
        emulator_profile_id: emulatorMode ? emulatorProfileId : '',
        rom_path: emulatorMode ? romPath : '',
      });
      await loadGames();
      // The game's controller override may have changed: refresh Play-with previews.
      useInputStore.getState().touch();
      onClose();
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal open={isOpen} onClose={onClose} title="Edit Game" size="lg">
      <div className="space-y-4">
        <GameStorageSection game={game} onChanged={loadGames} />

        <Input
          label="Title *"
          placeholder="Game title"
          value={form.title ?? ''}
          onChange={(e) => setField('title', e.target.value)}
        />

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

        {/* Install directory */}
        <div>
          <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
            Install Directory
          </label>
          <div className="flex gap-2">
            <input
              className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-2 focus:ring-violet-500/70 font-mono"
              placeholder="Optional install directory"
              value={form.install_directory ?? ''}
              onChange={(e) => setField('install_directory', e.target.value)}
            />
            <Button variant="secondary" size="sm" onClick={() => pickDir('install_directory')}>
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

        {/* Controller compatibility override */}
        <div className="border border-zinc-800 rounded-xl px-3 py-3 bg-zinc-900/30">
          <div className="flex items-center gap-2 mb-2">
            <Gamepad2 size={13} className="text-violet-300" />
            <span className="text-xs font-medium text-zinc-200">Controller Compatibility</span>
          </div>
          <p className="text-[11px] text-zinc-500 mb-2">
            Most games should stay on <span className="text-zinc-300">Auto</span>: they follow the controller you pick in
            Settings or next to the Play button. Use an override only when a game needs special handling.
          </p>
          <div className="grid grid-cols-2 sm:grid-cols-3 gap-1.5">
            {CONTROLLER_OVERRIDES.map(({ value: v, label }) => {
              const active = (form.controller_translation ?? 'default') === v;
              return (
                <button
                  key={v}
                  type="button"
                  onClick={() => setField('controller_translation', v === 'default' ? null : v)}
                  className={[
                    'py-1.5 px-2 text-xs rounded-lg border transition-colors',
                    active
                      ? 'bg-violet-600/80 border-violet-500 text-white'
                      : 'bg-zinc-800 border-zinc-700 text-zinc-400 hover:text-zinc-200 hover:border-zinc-600',
                  ].join(' ')}
                >
                  {label}
                </button>
              );
            })}
          </div>
          <p className="text-[11px] text-zinc-500 mt-2">
            {CONTROLLER_OVERRIDES.find((o) => o.value === (form.controller_translation ?? 'default'))?.hint ??
              CONTROLLER_OVERRIDES[0].hint}
          </p>
          {ctrlGlobal.input_device === 'keyboard' && (form.controller_translation ?? 'default') !== 'default' && (
            <p className="text-[11px] text-amber-400 mt-1">
              Keyboard is selected as your input device, so this override is skipped until you pick a controller.
            </p>
          )}
          {(form.controller_translation ?? 'default') === 'keymap' && (
            <Button
              variant="secondary"
              size="sm"
              className="mt-2 flex items-center gap-1.5"
              onClick={() => setShowKeyMappingEditor((v) => !v)}
            >
              <Keyboard size={13} />
              {showKeyMappingEditor ? 'Hide Key Mapping' : 'Configure Keys'}
            </Button>
          )}
          {(form.controller_translation ?? 'default') === 'keymap' && showKeyMappingEditor && (
            <KeyMappingEditor gameId={game.id} />
          )}
          {(form.controller_translation ?? 'default') === 'ds4windows' && !ctrlGlobal.ds4windows_path && (
            <p className="text-[11px] text-amber-400 mt-1">
              DS4Windows path is not set. Configure it in Settings before launching.
            </p>
          )}
        </div>

        {/* Controller-friendly flag (manual, tri-state) */}
        <div className="border border-zinc-800 rounded-xl px-3 py-3 bg-zinc-900/30">
          <div className="flex items-center gap-2 mb-2">
            <Gamepad2 size={13} className="text-emerald-300" />
            <span className="text-xs font-medium text-zinc-200">Controller Friendly</span>
          </div>
          <div className="flex gap-1.5 flex-wrap">
            {(
              [
                { value: null, label: 'Unknown' },
                { value: true, label: 'Controller friendly' },
                { value: false, label: 'Not friendly' },
              ] as { value: boolean | null; label: string }[]
            ).map(({ value: v, label }) => {
              const current = form.controller_friendly ?? null;
              const active = current === v;
              return (
                <button
                  key={label}
                  type="button"
                  onClick={() => setField('controller_friendly', v)}
                  className={[
                    'flex-1 py-1.5 text-xs rounded-lg border transition-colors',
                    active
                      ? 'bg-emerald-600/80 border-emerald-500 text-white'
                      : 'bg-zinc-800 border-zinc-700 text-zinc-400 hover:text-zinc-200 hover:border-zinc-600',
                  ].join(' ')}
                >
                  {label}
                </button>
              );
            })}
          </div>
          <p className="text-[11px] text-zinc-500 mt-2">
            Manually flag whether this game plays well with a controller. Use the filter in the
            library sidebar to show only controller-friendly games.
          </p>
        </div>

        {error && <p className="text-sm text-red-400">{error}</p>}

        <div className="flex gap-3 pt-2">
          <Button className="flex-1 justify-center" onClick={handleSubmit} disabled={saving}>
            {saving ? 'Saving…' : 'Save Changes'}
          </Button>
          <Button variant="secondary" onClick={onClose}>
            Cancel
          </Button>
        </div>
      </div>
    </Modal>
  );
}

import { useEffect, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import {
  Plus,
  Trash2,
  ChevronDown,
  ChevronUp,
  FolderOpen,
  Gamepad2,
  Play,
} from 'lucide-react';
import type {
  Emulator,
  EmulatorDefinition,
  EmulatorProfile,
  CreateEmulatorProfileRequest,
} from '../../types';
// EmulatorDefinition is used for the add-form definitions dropdown
import { api } from '../../api';
import { Modal } from '../ui/Modal';
import { Button } from '../ui/Button';
import { Input } from '../ui/Input';

interface EmulatorsModalProps {
  open: boolean;
  onClose: () => void;
}

export function EmulatorsModal({ open: isOpen, onClose }: EmulatorsModalProps) {
  const [emulators, setEmulators] = useState<Emulator[]>([]);
  const [definitions, setDefinitions] = useState<EmulatorDefinition[]>([]);
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [profilesMap, setProfilesMap] = useState<Record<string, EmulatorProfile[]>>({});
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState('');
  const [launchError, setLaunchError] = useState<Record<string, string>>({});

  // Add emulator form
  const [newDefId, setNewDefId] = useState('');
  const [newName, setNewName] = useState('');
  const [newInstallDir, setNewInstallDir] = useState('');

  useEffect(() => {
    if (!isOpen) return;
    api.emulators.list().then(setEmulators).catch(() => {});
    api.emulators.listDefinitions().then(setDefinitions).catch(() => {});
  }, [isOpen]);

  const loadProfiles = async (emulatorId: string) => {
    if (profilesMap[emulatorId]) return;
    const profiles = await api.emulators.listProfiles(emulatorId).catch(() => []);
    setProfilesMap((m) => ({ ...m, [emulatorId]: profiles }));
  };

  const toggleExpand = (id: string) => {
    if (expandedId === id) {
      setExpandedId(null);
    } else {
      setExpandedId(id);
      loadProfiles(id);
    }
  };

  const pickDir = async () => {
    const path = await open({ directory: true, multiple: false });
    if (typeof path === 'string') setNewInstallDir(path);
  };

  const handleDefChange = (defId: string) => {
    setNewDefId(defId);
    const def = definitions.find((d) => d.id === defId);
    if (def && !newName) setNewName(def.name);
  };

  const handleAddEmulator = async () => {
    if (!newDefId) { setError('Select an emulator type'); return; }
    if (!newInstallDir) { setError('Set the installation directory'); return; }
    setError('');
    setAdding(true);
    try {
      const em = await api.emulators.create({
        definition_id: newDefId,
        name: newName || (definitions.find((d) => d.id === newDefId)?.name ?? newDefId),
        install_dir: newInstallDir,
      });
      // Auto-create profiles from the definition.
      const def = definitions.find((d) => d.id === newDefId);
      if (def) {
        for (const dp of def.profiles) {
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
      }
      const updated = await api.emulators.list();
      setEmulators(updated);
      setNewDefId('');
      setNewName('');
      setNewInstallDir('');
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setAdding(false);
    }
  };

  const handleDeleteEmulator = async (id: string) => {
    await api.emulators.delete(id).catch(() => {});
    setEmulators((prev) => prev.filter((e) => e.id !== id));
    if (expandedId === id) setExpandedId(null);
  };

  const handleLaunchStandalone = async (id: string) => {
    setLaunchError((prev) => ({ ...prev, [id]: '' }));
    try {
      await api.emulators.launchStandalone(id);
    } catch (e: unknown) {
      setLaunchError((prev) => ({
        ...prev,
        [id]: e instanceof Error ? e.message : String(e),
      }));
    }
  };

  const handleDeleteProfile = async (emulatorId: string, profileId: string) => {
    await api.emulators.deleteProfile(profileId).catch(() => {});
    setProfilesMap((m) => ({
      ...m,
      [emulatorId]: (m[emulatorId] ?? []).filter((p) => p.id !== profileId),
    }));
  };

  return (
    <Modal open={isOpen} onClose={onClose} title="Emulators" size="lg">
      <div className="space-y-4">
        {/* Installed emulators list */}
        {emulators.length === 0 ? (
          <p className="text-sm text-zinc-400 text-center py-4">
            No emulators configured yet. Add one below.
          </p>
        ) : (
          <ul className="space-y-2">
            {emulators.map((em) => (
              <li key={em.id} className="rounded-xl border border-zinc-700/50 bg-zinc-900/60 overflow-hidden">
                <div className="flex items-center gap-3 px-4 py-3">
                  <Gamepad2 size={16} className="text-violet-400 shrink-0" />
                  <div className="flex-1 min-w-0">
                    <p className="text-sm font-medium text-zinc-100 truncate">{em.name}</p>
                    <p className="text-xs text-zinc-500 truncate">{em.install_dir}</p>
                    {launchError[em.id] && (
                      <p className="text-[10px] text-red-400 mt-0.5 truncate" title={launchError[em.id]}>
                        {launchError[em.id]}
                      </p>
                    )}
                  </div>
                  <button
                    onClick={() => handleLaunchStandalone(em.id)}
                    className="p-1 text-zinc-400 hover:text-violet-300"
                    title="Open emulator (no game)"
                  >
                    <Play size={14} />
                  </button>
                  <button
                    onClick={() => toggleExpand(em.id)}
                    className="p-1 text-zinc-400 hover:text-white"
                    title="Show profiles"
                  >
                    {expandedId === em.id ? <ChevronUp size={15} /> : <ChevronDown size={15} />}
                  </button>
                  <button
                    onClick={() => handleDeleteEmulator(em.id)}
                    className="p-1 text-zinc-500 hover:text-red-400"
                    title="Remove emulator"
                  >
                    <Trash2 size={14} />
                  </button>
                </div>

                {expandedId === em.id && (
                  <div className="border-t border-zinc-700/50 px-4 py-2 space-y-1">
                    <ProfileList
                      emulatorId={em.id}
                      profiles={profilesMap[em.id] ?? []}
                      onDelete={(pid) => handleDeleteProfile(em.id, pid)}
                      onAdd={(req) =>
                        api.emulators
                          .createProfile(req)
                          .then((p) =>
                            setProfilesMap((m) => ({
                              ...m,
                              [em.id]: [...(m[em.id] ?? []), p],
                            }))
                          )
                          .catch(() => {})
                      }
                    />
                  </div>
                )}
              </li>
            ))}
          </ul>
        )}

        {/* Add emulator form */}
        <div className="border border-zinc-700/50 rounded-xl p-4 space-y-3 bg-zinc-900/30">
          <p className="text-xs font-semibold text-zinc-300 uppercase tracking-wider">
            Add emulator
          </p>

          <div>
            <label className="text-xs text-zinc-400 uppercase tracking-wide block mb-1">
              Type
            </label>
            <select
              className="w-full rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 focus:outline-none focus:ring-2 focus:ring-violet-500/70"
              value={newDefId}
              onChange={(e) => handleDefChange(e.target.value)}
            >
              <option value="">— Select emulator type —</option>
              {definitions.map((d) => (
                <option key={d.id} value={d.id}>{d.name}</option>
              ))}
            </select>
          </div>

          <Input
            label="Display name"
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            placeholder="PCSX2 — My Install"
          />

          <div>
            <label className="text-xs text-zinc-400 uppercase tracking-wide block mb-1">
              Installation directory
            </label>
            <div className="flex gap-2">
              <input
                className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 font-mono focus:outline-none focus:ring-2 focus:ring-violet-500/70"
                placeholder="C:\Emulators\PCSX2"
                value={newInstallDir}
                onChange={(e) => setNewInstallDir(e.target.value)}
              />
              <Button variant="secondary" size="sm" onClick={pickDir}>
                <FolderOpen size={15} />
              </Button>
            </div>
          </div>

          {error && <p className="text-xs text-red-400">{error}</p>}

          <Button onClick={handleAddEmulator} disabled={adding} className="w-full justify-center">
            <Plus size={15} />
            {adding ? 'Adding…' : 'Add Emulator'}
          </Button>
        </div>
      </div>
    </Modal>
  );
}

// ---------------------------------------------------------------------------

function ProfileList({
  emulatorId,
  profiles,
  onDelete,
  onAdd,
}: {
  emulatorId: string;
  profiles: EmulatorProfile[];
  onDelete: (id: string) => void;
  onAdd: (req: CreateEmulatorProfileRequest) => void;
}) {
  const [showAdd, setShowAdd] = useState(false);
  const [form, setForm] = useState<Partial<CreateEmulatorProfileRequest>>({
    emulator_id: emulatorId,
    kind: 'custom',
    arguments_template: '{ImagePath}',
    platforms: [],
  });

  if (profiles.length === 0 && !showAdd) {
    return (
      <div className="flex items-center justify-between py-1">
        <p className="text-xs text-zinc-500">No profiles</p>
        <button onClick={() => setShowAdd(true)} className="text-xs text-violet-400 hover:text-violet-300">
          + Add custom profile
        </button>
      </div>
    );
  }

  return (
    <div className="space-y-1">
      {profiles.map((p) => (
        <div key={p.id} className="flex items-center gap-2 py-0.5">
          <span className="flex-1 text-xs text-zinc-300 truncate">
            {p.name}
            <span className="ml-1.5 text-zinc-600">{p.kind === 'builtin' ? '(built-in)' : '(custom)'}</span>
          </span>
          <button
            onClick={() => onDelete(p.id)}
            className="text-zinc-600 hover:text-red-400 p-0.5"
          >
            <Trash2 size={12} />
          </button>
        </div>
      ))}

      {!showAdd && (
        <button onClick={() => setShowAdd(true)} className="text-xs text-violet-400 hover:text-violet-300 mt-1">
          + Add custom profile
        </button>
      )}

      {showAdd && (
        <div className="mt-2 border border-zinc-700/50 rounded-lg p-3 space-y-2 bg-zinc-900/40">
          <p className="text-xs font-semibold text-zinc-300">New custom profile</p>
          <input
            className="w-full rounded bg-zinc-800 border border-zinc-600 px-2 py-1.5 text-xs text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-1 focus:ring-violet-500/70"
            placeholder="Profile name"
            value={form.name ?? ''}
            onChange={(e) => setForm((f) => ({ ...f, name: e.target.value }))}
          />
          <div>
            <p className="text-xs text-zinc-500 mb-0.5">
              Arguments template — use <code className="text-violet-300">&#123;ImagePath&#125;</code>
            </p>
            <input
              className="w-full rounded bg-zinc-800 border border-zinc-600 px-2 py-1.5 text-xs text-zinc-100 font-mono placeholder-zinc-500 focus:outline-none focus:ring-1 focus:ring-violet-500/70"
              placeholder='"{ImagePath}"'
              value={form.arguments_template ?? ''}
              onChange={(e) => setForm((f) => ({ ...f, arguments_template: e.target.value }))}
            />
          </div>
          <input
            className="w-full rounded bg-zinc-800 border border-zinc-600 px-2 py-1.5 text-xs text-zinc-100 font-mono placeholder-zinc-500 focus:outline-none focus:ring-1 focus:ring-violet-500/70"
            placeholder="Path to emulator executable (optional override)"
            value={form.executable_path ?? ''}
            onChange={(e) => setForm((f) => ({ ...f, executable_path: e.target.value }))}
          />
          <div className="flex gap-2 pt-1">
            <Button
              size="sm"
              onClick={() => {
                if (!form.name) return;
                onAdd({
                  emulator_id: emulatorId,
                  kind: 'custom',
                  built_in_profile_id: undefined,
                  name: form.name,
                  executable_path: form.executable_path || undefined,
                  arguments_template: form.arguments_template ?? '',
                  working_directory: undefined,
                  platforms: [],
                });
                setShowAdd(false);
                setForm({ emulator_id: emulatorId, kind: 'custom', arguments_template: '{ImagePath}', platforms: [] });
              }}
            >
              Save
            </Button>
            <Button variant="secondary" size="sm" onClick={() => setShowAdd(false)}>
              Cancel
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}


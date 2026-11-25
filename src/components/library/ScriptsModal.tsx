import { useEffect, useState } from 'react';
import { Plus, Trash2 } from 'lucide-react';
import type { CreateScriptRequest, LaunchScript } from '../../types';
import { api } from '../../api';
import { useScriptsStore } from '../../store';
import { Modal } from '../ui/Modal';
import { Input } from '../ui/Input';
import { Button } from '../ui/Button';

interface ScriptsModalProps {
  open: boolean;
  onClose: () => void;
  gameId: string;
  gameTitle: string;
}

const empty = (): Partial<CreateScriptRequest> => ({
  script_type: 'pre_launch',
  run_on_error: false,
  sort_order: 0,
});

export function ScriptsModal({ open: isOpen, onClose, gameId, gameTitle }: ScriptsModalProps) {
  const { scripts, loadScripts, addScript, removeScript } = useScriptsStore();
  const gameScripts = scripts[gameId] ?? [];
  const [adding, setAdding] = useState(false);
  const [form, setForm] = useState<Partial<CreateScriptRequest>>(empty());
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    if (isOpen) loadScripts(gameId);
  }, [isOpen, gameId, loadScripts]);

  const preScripts = gameScripts.filter((s) => s.script_type === 'pre_launch');
  const postScripts = gameScripts.filter((s) => s.script_type === 'post_exit');

  const handleAdd = async () => {
    if (!form.name?.trim() || !form.command?.trim()) {
      setError('Name and command are required');
      return;
    }
    setError('');
    setSaving(true);
    try {
      const script = await api.scripts.create({
        game_id: gameId,
        script_type: form.script_type ?? 'pre_launch',
        name: form.name!,
        command: form.command!,
        arguments: form.arguments,
        working_directory: form.working_directory,
        run_on_error: form.run_on_error,
        sort_order: form.sort_order,
      });
      addScript(script);
      setAdding(false);
      setForm(empty());
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async (script: LaunchScript) => {
    await api.scripts.delete(script.id);
    removeScript(gameId, script.id);
  };

  const ScriptList = ({ items, label }: { items: LaunchScript[]; label: string }) => (
    <div>
      <h3 className="text-xs font-semibold text-zinc-400 uppercase tracking-wider mb-2">{label}</h3>
      {items.length === 0 ? (
        <p className="text-sm text-zinc-600 italic">No scripts</p>
      ) : (
        <ul className="space-y-2">
          {items.map((s) => (
            <li
              key={s.id}
              className="flex items-center gap-3 bg-zinc-800/60 border border-zinc-700/50 rounded-lg px-3 py-2"
            >
              <div className="flex-1 min-w-0">
                <p className="text-sm font-medium text-zinc-200 truncate">{s.name}</p>
                <p className="text-xs text-zinc-500 font-mono truncate">
                  {s.command} {s.arguments ?? ''}
                </p>
              </div>
              {s.run_on_error && (
                <span className="text-xs bg-amber-600/30 text-amber-400 border border-amber-600/40 px-1.5 py-0.5 rounded-full shrink-0">
                  on error
                </span>
              )}
              <button
                onClick={() => handleDelete(s)}
                className="text-zinc-600 hover:text-red-400 transition-colors shrink-0"
              >
                <Trash2 size={14} />
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );

  return (
    <Modal open={isOpen} onClose={onClose} title={`Scripts — ${gameTitle}`} size="lg">
      <div className="space-y-5">
        <ScriptList items={preScripts} label="Pre-Launch Scripts" />
        <ScriptList items={postScripts} label="Post-Exit Scripts" />

        {/* Add form */}
        {adding ? (
          <div className="bg-zinc-800/40 border border-zinc-700/50 rounded-xl p-4 space-y-3">
            <h3 className="text-sm font-semibold text-zinc-300">New Script</h3>

            <div className="grid grid-cols-2 gap-3">
              <Input
                label="Name"
                placeholder="e.g. Steam overlay"
                value={form.name ?? ''}
                onChange={(e) => setForm((f) => ({ ...f, name: e.target.value }))}
              />
              <div>
                <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
                  Type
                </label>
                <select
                  className="w-full rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 focus:outline-none focus:ring-2 focus:ring-violet-500/70"
                  value={form.script_type ?? 'pre_launch'}
                  onChange={(e) =>
                    setForm((f) => ({
                      ...f,
                      script_type: e.target.value as 'pre_launch' | 'post_exit',
                    }))
                  }
                >
                  <option value="pre_launch">Pre-Launch</option>
                  <option value="post_exit">Post-Exit</option>
                </select>
              </div>
            </div>

            <Input
              label="Command"
              placeholder='e.g. C:\tools\overlay.exe'
              value={form.command ?? ''}
              onChange={(e) => setForm((f) => ({ ...f, command: e.target.value }))}
            />

            <Input
              label="Arguments"
              placeholder="Optional arguments"
              value={form.arguments ?? ''}
              onChange={(e) => setForm((f) => ({ ...f, arguments: e.target.value }))}
            />

            <label className="flex items-center gap-2 cursor-pointer text-sm text-zinc-300">
              <input
                type="checkbox"
                className="accent-violet-600"
                checked={form.run_on_error ?? false}
                onChange={(e) => setForm((f) => ({ ...f, run_on_error: e.target.checked }))}
              />
              Run even when game exits with error
            </label>

            {error && <p className="text-xs text-red-400">{error}</p>}

            <div className="flex gap-2 pt-1">
              <Button size="sm" onClick={handleAdd} disabled={saving}>
                {saving ? 'Saving…' : 'Save Script'}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => {
                  setAdding(false);
                  setForm(empty());
                  setError('');
                }}
              >
                Cancel
              </Button>
            </div>
          </div>
        ) : (
          <Button variant="secondary" onClick={() => setAdding(true)} className="w-full justify-center">
            <Plus size={15} />
            Add Script
          </Button>
        )}
      </div>
    </Modal>
  );
}

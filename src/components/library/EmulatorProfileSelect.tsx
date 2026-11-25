import { useEffect, useState } from 'react';
import { Gamepad2 } from 'lucide-react';
import type { Emulator, EmulatorProfile } from '../../types';
import { api } from '../../api';

interface Props {
  value: string;
  onChange: (profileId: string, profile: EmulatorProfile | null) => void;
}

export function EmulatorProfileSelect({ value, onChange }: Props) {
  const [emulators, setEmulators] = useState<Emulator[]>([]);
  const [profiles, setProfiles] = useState<EmulatorProfile[]>([]);
  const [selectedEmulatorId, setSelectedEmulatorId] = useState('');
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    api.emulators.list().then(setEmulators).catch(() => {});
  }, []);

  useEffect(() => {
    if (!selectedEmulatorId) { setProfiles([]); return; }
    setLoading(true);
    api.emulators.listProfiles(selectedEmulatorId)
      .then(setProfiles)
      .catch(() => setProfiles([]))
      .finally(() => setLoading(false));
  }, [selectedEmulatorId]);

  const handleProfileChange = (profileId: string) => {
    const profile = profiles.find((p) => p.id === profileId) ?? null;
    onChange(profileId, profile);
  };

  return (
    <div className="space-y-2">
      <div>
        <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
          Emulator
        </label>
        {emulators.length === 0 ? (
          <p className="text-xs text-amber-400">
            No emulators configured yet. Add one in the Emulators panel.
          </p>
        ) : (
          <select
            className="w-full rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 focus:outline-none focus:ring-2 focus:ring-violet-500/70"
            value={selectedEmulatorId}
            onChange={(e) => { setSelectedEmulatorId(e.target.value); onChange('', null); }}
          >
            <option value="">— Select emulator —</option>
            {emulators.map((em) => (
              <option key={em.id} value={em.id}>{em.name}</option>
            ))}
          </select>
        )}
      </div>

      {selectedEmulatorId && (
        <div>
          <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide block mb-1">
            Profile
          </label>
          {loading ? (
            <p className="text-xs text-zinc-500">Loading profiles…</p>
          ) : profiles.length === 0 ? (
            <p className="text-xs text-amber-400">
              No profiles for this emulator. Add one in the Emulators panel.
            </p>
          ) : (
            <select
              className="w-full rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 focus:outline-none focus:ring-2 focus:ring-violet-500/70"
              value={value}
              onChange={(e) => handleProfileChange(e.target.value)}
            >
              <option value="">— Select profile —</option>
              {profiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                  {p.kind === 'builtin' ? ' (built-in)' : ' (custom)'}
                </option>
              ))}
            </select>
          )}
        </div>
      )}

      {value && (
        <div className="flex items-center gap-1.5 text-xs text-violet-400">
          <Gamepad2 size={13} />
          Emulator profile selected — ROM path required below.
        </div>
      )}
    </div>
  );
}

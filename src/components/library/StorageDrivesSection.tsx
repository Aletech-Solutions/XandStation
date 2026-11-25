import { useEffect, useState } from 'react';
import { HardDrive, Loader2 } from 'lucide-react';
import type { DiskUsageInfo } from '../../types';
import { api } from '../../api';
import { formatBytes } from '../../utils/format';

/**
 * Shows every local fixed drive with a size/fill bar. Rendered inside the
 * shared SettingsModal, so it appears identically in windowed and Big
 * Picture fullscreen modes.
 */
export function StorageDrivesSection() {
  const [drives, setDrives] = useState<DiskUsageInfo[] | null>(null);
  const [error, setError] = useState('');

  useEffect(() => {
    let active = true;
    api.storage
      .listDriveUsage()
      .then((d) => {
        if (active) setDrives(d);
      })
      .catch((e) => {
        if (active) setError(e instanceof Error ? e.message : String(e));
      });
    return () => {
      active = false;
    };
  }, []);

  return (
    <section className="border-t border-zinc-800 pt-5">
      <h3 className="text-sm font-semibold text-zinc-200 mb-1 flex items-center gap-2">
        <HardDrive size={14} className="text-emerald-300" />
        Drives
      </h3>
      <p className="text-xs text-zinc-400 mb-4">
        Local disk capacity and how full each drive is.
      </p>

      {error && <p className="text-xs text-red-400">{error}</p>}

      {drives === null && !error ? (
        <div className="flex items-center gap-2 text-xs text-zinc-500">
          <Loader2 size={14} className="animate-spin" /> Reading drives…
        </div>
      ) : drives && drives.length === 0 ? (
        <p className="text-xs text-zinc-500">No local drives detected.</p>
      ) : (
        <div className="space-y-3">
          {drives?.map((d) => (
            <DriveUsageBar key={d.path} drive={d} />
          ))}
        </div>
      )}
    </section>
  );
}

function DriveUsageBar({ drive }: { drive: DiskUsageInfo }) {
  const pct = Math.min(100, Math.max(0, drive.used_percent));
  // Green under 75%, amber up to 90%, red beyond — a quick "am I running
  // out of room" cue.
  const barColor = pct >= 90 ? 'bg-red-500' : pct >= 75 ? 'bg-amber-500' : 'bg-emerald-500';

  return (
    <div className="bg-zinc-900/60 border border-zinc-800 rounded-xl px-3 py-2.5">
      <div className="flex items-center justify-between text-xs mb-1.5">
        <span className="font-medium text-zinc-100">{drive.path}</span>
        <span className="text-zinc-400">
          {formatBytes(drive.used_bytes)} / {formatBytes(drive.total_bytes)} ({pct.toFixed(0)}%)
        </span>
      </div>
      <div className="h-2 w-full overflow-hidden rounded-full bg-zinc-800">
        <div
          className={`h-full rounded-full ${barColor} transition-all`}
          style={{ width: `${pct}%` }}
        />
      </div>
      <div className="mt-1 text-[11px] text-zinc-500">{formatBytes(drive.available_bytes)} free</div>
    </div>
  );
}

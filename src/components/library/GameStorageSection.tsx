import { useEffect, useState } from 'react';
import {
  Archive,
  DownloadCloud,
  HardDrive,
  Loader2,
  Cloud,
  AlertTriangle,
} from 'lucide-react';
import type { DuplicateMatch, Game, VaultPeer, VaultTransfer } from '../../types';
import { api } from '../../api';
import { Button } from '../ui/Button';
import { ConfigureLaunchPanel } from './ConfigureLaunchPanel';
import { formatBytes } from '../../utils/format';

interface Props {
  game: Game;
  onChanged?: () => void;
}

/**
 * Archive/Restore controls for a game, backed by the local XandVault node.
 * Shows the current storage status, lets the user archive a local game to a
 * cold-storage peer or restore an archived one, and polls live transfer
 * progress while a transfer is in flight.
 */
export function GameStorageSection({ game, onChanged }: Props) {
  const [configured, setConfigured] = useState<boolean | null>(null);
  const [peers, setPeers] = useState<VaultPeer[]>([]);
  const [status, setStatus] = useState<string>(game.storage_status ?? 'local');
  const [transfer, setTransfer] = useState<VaultTransfer | null>(null);
  const [busy, setBusy] = useState(false);
  const [busyLabel, setBusyLabel] = useState('');
  const [pickPeer, setPickPeer] = useState(false);
  const [dupMatch, setDupMatch] = useState<{ peerId: string; match: DuplicateMatch } | null>(null);
  const [error, setError] = useState('');
  // Own copy of the game's launch-relevant fields, refreshed after a restore
  // reconciles them — the `game` prop is a snapshot from whichever parent
  // opened this view and won't necessarily update on its own once the
  // restore's automatic reconfiguration lands.
  const [liveGame, setLiveGame] = useState<Game>(game);
  const [suggestedExecutables, setSuggestedExecutables] = useState<string[]>([]);

  useEffect(() => {
    setLiveGame(game);
  }, [game]);

  useEffect(() => {
    setStatus(game.storage_status ?? 'local');
    api.vault
      .getConfig()
      .then((c) => {
        setConfigured(c.configured);
        if (c.configured) {
          api.vault.listPeers().then(setPeers).catch(() => setPeers([]));
        }
      })
      .catch(() => setConfigured(false));
  }, [game.id, game.storage_status]);

  // Poll transfer status while transferring.
  useEffect(() => {
    if (status !== 'transferring' || !configured) return;
    let active = true;
    const poll = async () => {
      try {
        const t = await api.vault.transferStatus(game.id);
        if (!active) return;
        setTransfer(t);
        if (t && ['completed', 'failed', 'cancelled'].includes(t.status)) {
          const wasRestore = t.direction === 'inbound';
          setStatus(t.status === 'completed'
            ? (t.direction === 'outbound' ? 'archived' : 'local')
            : (t.direction === 'outbound' ? 'local' : 'archived'));

          if (t.status === 'completed' && wasRestore) {
            // The vault node commits restored files under its own storage
            // root, almost never the original path, so re-point this game's
            // executable/rom/emulator at the new location (or flag it for
            // manual setup if no metadata sidecar could tell us how).
            try {
              const result = await api.vault.finalizeRestore(game.id);
              if (!active) return;
              if (result.game) setLiveGame(result.game);
              setSuggestedExecutables(result.suggested_executables ?? []);
            } catch {
              /* non-fatal — the game is still restored, just needs manual config */
            }
          }
          onChanged?.();
        }
      } catch {
        /* keep polling */
      }
    };
    poll();
    const id = setInterval(poll, 2000);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, [status, configured, game.id, onChanged]);

  const doArchive = async (peerId: string) => {
    setBusy(true);
    setBusyLabel('Preparing archive… this can take a while for large games');
    setError('');
    setPickPeer(false);
    setDupMatch(null);
    try {
      const t = await api.vault.archive(game.id, peerId);
      setTransfer(t);
      setStatus('transferring');
      onChanged?.();
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
      setBusyLabel('');
    }
  };

  // Before actually copying anything, check whether the target peer already
  // holds a copy of this exact game (same title + folder size) — happens
  // when a folder was archived once before, or manually placed on cold
  // storage outside the app. If so, offer to just link to it instead of
  // re-transferring potentially hundreds of gigabytes for nothing.
  const pickPeerAndCheck = async (peerId: string) => {
    setPickPeer(false);
    setBusy(true);
    setBusyLabel('Checking for an existing copy on this server…');
    setError('');
    try {
      const match = await api.vault.findDuplicateArchive(game.id, peerId);
      if (match) {
        setDupMatch({ peerId, match });
        setBusy(false);
        setBusyLabel('');
      } else {
        await doArchive(peerId);
      }
    } catch {
      // Non-fatal — the check itself failing shouldn't block archiving.
      await doArchive(peerId);
    }
  };

  const doLinkExisting = async () => {
    if (!dupMatch) return;
    const { peerId, match } = dupMatch;
    setBusy(true);
    setBusyLabel('Linking to existing copy and freeing local space…');
    setError('');
    setDupMatch(null);
    try {
      const updated = await api.vault.linkExistingArchive(
        game.id,
        peerId,
        match.vault_game_id,
        match.local_size_bytes,
      );
      setLiveGame(updated);
      setStatus('archived');
      onChanged?.();
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
      setBusyLabel('');
    }
  };

  const doRestore = async () => {
    setBusy(true);
    setBusyLabel('Starting restore…');
    setError('');
    try {
      const t = await api.vault.restore(game.id);
      setTransfer(t);
      setStatus('transferring');
      onChanged?.();
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
      setBusyLabel('');
    }
  };

  const needsLaunchConfig =
    status === 'local' &&
    !liveGame.executable_path?.trim() &&
    !liveGame.emulator_profile_id;

  useEffect(() => {
    if (!needsLaunchConfig || !liveGame.install_directory || suggestedExecutables.length > 0) return;
    api.vault
      .suggestExecutables(liveGame.install_directory)
      .then(setSuggestedExecutables)
      .catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [needsLaunchConfig, liveGame.install_directory]);

  if (configured === false) {
    return (
      <div className="rounded-lg border border-zinc-800 bg-zinc-900/40 px-3 py-2 text-xs text-zinc-400">
        <span className="flex items-center gap-2">
          <HardDrive size={14} className="text-zinc-500" />
          Configure a XandVault node in Settings → Cold Storage to archive this
          game.
        </span>
      </div>
    );
  }

  const pct =
    transfer && transfer.bytes_total > 0
      ? Math.round((transfer.bytes_done / transfer.bytes_total) * 100)
      : 0;

  return (
    <div className="rounded-lg border border-zinc-800 bg-zinc-900/40 p-3">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2 text-sm font-medium text-zinc-200">
          <HardDrive size={14} className="text-sky-300" />
          Storage
          <StatusBadge status={status} />
        </div>

        <div className="flex items-center gap-2">
          {busy && (
            <span className="flex items-center gap-2 text-xs text-amber-300">
              <Loader2 size={14} className="animate-spin" />
              {busyLabel || 'Working…'}
            </span>
          )}
          {!busy && status === 'local' && !pickPeer && (
            <Button
              variant="ghost"
              onClick={() => setPickPeer(true)}
              disabled={peers.length === 0}
              title={peers.length === 0 ? 'Add a peer in the vault dashboard' : 'Archive to cold storage'}
            >
              <Archive size={16} /> Archive
            </Button>
          )}
          {!busy && status === 'archived' && (
            <Button variant="ghost" onClick={doRestore}>
              <DownloadCloud size={16} />
              Restore
            </Button>
          )}
          {!busy && status === 'transferring' && (
            <span className="flex items-center gap-2 text-xs text-amber-300">
              <Loader2 size={14} className="animate-spin" />
              {transfer ? `${pct}%` : 'Working…'}
            </span>
          )}
        </div>
      </div>

      {pickPeer && !busy && (
        <div className="mt-3 space-y-1.5">
          <div className="text-xs text-zinc-400">Archive to which server?</div>
          {peers.map((p) => (
            <button
              key={p.id}
              onClick={() => pickPeerAndCheck(p.id)}
              className="flex w-full items-center gap-2 rounded-md bg-zinc-800/70 px-2 py-1.5 text-left text-xs text-zinc-200 hover:bg-zinc-700"
            >
              <Cloud size={12} /> {p.name}{' '}
              <span className="text-zinc-500">{p.base_url}</span>
            </button>
          ))}
          <button
            onClick={() => setPickPeer(false)}
            className="text-xs text-zinc-500 hover:text-zinc-300"
          >
            Cancel
          </button>
        </div>
      )}

      {dupMatch && !busy && (
        <div className="mt-3 space-y-2 rounded-md border border-sky-500/30 bg-sky-500/10 p-2.5">
          <p className="text-xs text-sky-200">
            This server already has a matching copy of <strong>{dupMatch.match.title}</strong>{' '}
            ({formatBytes(dupMatch.match.remote_size_bytes)}, vs.{' '}
            {formatBytes(dupMatch.match.local_size_bytes)} locally). Link to it instead of
            re-uploading?
          </p>
          <div className="flex gap-2">
            <Button variant="primary" onClick={doLinkExisting}>
              Link &amp; Free Local Space
            </Button>
            <Button variant="ghost" onClick={() => doArchive(dupMatch.peerId)}>
              Upload Anyway
            </Button>
            <button
              onClick={() => setDupMatch(null)}
              className="text-xs text-zinc-500 hover:text-zinc-300"
            >
              Cancel
            </button>
          </div>
        </div>
      )}

      {status === 'transferring' && transfer && (
        <div className="mt-3 h-1.5 w-full overflow-hidden rounded-full bg-zinc-800">
          <div
            className="h-full rounded-full bg-gradient-to-r from-sky-500 to-indigo-500 transition-all"
            style={{ width: `${pct}%` }}
          />
        </div>
      )}

      {!busy && status === 'local' && !pickPeer && configured && peers.length === 0 && (
        <p className="mt-2 text-xs text-zinc-500">
          No cold-storage peers found — add one in the vault dashboard to enable archiving.
        </p>
      )}

      {needsLaunchConfig && (
        <ConfigureLaunchPanel
          game={liveGame}
          suggestedExecutables={suggestedExecutables}
          onSaved={(updated) => {
            setLiveGame(updated);
            onChanged?.();
          }}
        />
      )}

      {error && (
        <p className="mt-2 flex items-center gap-1 text-xs text-red-400">
          <AlertTriangle size={12} /> {error}
        </p>
      )}
    </div>
  );
}

function StatusBadge({ status }: { status: string }) {
  const map: Record<string, { cls: string; label: string }> = {
    local: { cls: 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30', label: 'Local' },
    archived: { cls: 'bg-sky-500/15 text-sky-300 border-sky-500/30', label: 'Archived' },
    transferring: { cls: 'bg-amber-500/15 text-amber-300 border-amber-500/30', label: 'Transferring' },
  };
  const m = map[status] ?? map.local;
  return (
    <span className={`rounded-full border px-2 py-0.5 text-[11px] font-medium ${m.cls}`}>
      {m.label}
    </span>
  );
}

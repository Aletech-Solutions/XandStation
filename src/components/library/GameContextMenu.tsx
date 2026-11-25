import { useEffect, useRef, useState } from 'react';
import {
  Play,
  Heart,
  Settings,
  Trash2,
  Archive,
  DownloadCloud,
  Loader2,
  Cloud,
} from 'lucide-react';
import type { Game, VaultPeer } from '../../types';
import { api } from '../../api';

interface Props {
  game: Game;
  x: number;
  y: number;
  onClose: () => void;
  onPlay: () => void;
  onToggleFavorite: () => void;
  onEdit: () => void;
  onDelete: () => void;
  /** Called after an archive/restore transfer is kicked off, so the caller
   * can refresh the library list and pick up the new storage_status. */
  onChanged?: () => void;
}

/**
 * Right-click context menu for a game card. Surfaces the everyday actions
 * (play, favorite, edit, remove) plus a direct Archive/Restore shortcut to
 * the local XandVault node, so cold-storage moves don't require opening the
 * full Edit modal.
 */
export function GameContextMenu({
  game,
  x,
  y,
  onClose,
  onPlay,
  onToggleFavorite,
  onEdit,
  onDelete,
  onChanged,
}: Props) {
  const [showPeers, setShowPeers] = useState(false);
  const [peers, setPeers] = useState<VaultPeer[]>([]);
  const [vaultConfigured, setVaultConfigured] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const ref = useRef<HTMLDivElement>(null);

  const status = game.storage_status ?? 'local';

  useEffect(() => {
    api.vault
      .getConfig()
      .then((c) => setVaultConfigured(c.configured))
      .catch(() => setVaultConfigured(false));
  }, []);

  useEffect(() => {
    const handleClick = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const handleKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('mousedown', handleClick);
    window.addEventListener('keydown', handleKey);
    return () => {
      window.removeEventListener('mousedown', handleClick);
      window.removeEventListener('keydown', handleKey);
    };
  }, [onClose]);

  // Clamp the menu inside the viewport so it doesn't spill off-screen when
  // right-clicking near an edge.
  const menuWidth = 220;
  const menuHeight = showPeers ? 320 : 260;
  const left = Math.min(x, window.innerWidth - menuWidth - 8);
  const top = Math.min(y, window.innerHeight - menuHeight - 8);

  const startArchive = async () => {
    if (peers.length === 0) {
      setBusy(true);
      setError('');
      try {
        const list = await api.vault.listPeers();
        setPeers(list);
        if (list.length === 0) {
          setError('No cold-storage peers paired yet.');
          setBusy(false);
          return;
        }
      } catch (e: unknown) {
        setError(e instanceof Error ? e.message : String(e));
        setBusy(false);
        return;
      }
      setBusy(false);
    }
    setShowPeers(true);
  };

  const doArchive = async (peerId: string) => {
    setBusy(true);
    setError('');
    try {
      await api.vault.archive(game.id, peerId);
      onChanged?.();
      onClose();
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };

  const doRestore = async () => {
    setBusy(true);
    setError('');
    try {
      await api.vault.restore(game.id);
      onChanged?.();
      onClose();
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };

  return (
    <div
      ref={ref}
      className="fixed z-[70] w-56 rounded-xl border border-zinc-700 bg-zinc-900/95 backdrop-blur-sm shadow-2xl py-1.5 text-sm"
      style={{ left, top }}
    >
      <div className="px-3 py-1.5 text-xs font-semibold text-zinc-400 truncate border-b border-zinc-800 mb-1">
        {game.title}
      </div>

      <MenuItem icon={<Play size={14} />} label="Play" onClick={() => { onPlay(); onClose(); }} />
      <MenuItem
        icon={<Heart size={14} fill={game.is_favorite ? 'currentColor' : 'none'} />}
        label={game.is_favorite ? 'Remove Favorite' : 'Add to Favorites'}
        onClick={() => { onToggleFavorite(); onClose(); }}
      />
      <MenuItem icon={<Settings size={14} />} label="Edit Game" onClick={() => { onEdit(); onClose(); }} />

      {vaultConfigured && (
        <>
          <div className="my-1 border-t border-zinc-800" />
          {!showPeers ? (
            <>
              {status === 'local' && (
                <MenuItem
                  icon={busy ? <Loader2 size={14} className="animate-spin" /> : <Archive size={14} />}
                  label="Archive to Cold Storage"
                  onClick={startArchive}
                  disabled={busy}
                />
              )}
              {status === 'archived' && (
                <MenuItem
                  icon={busy ? <Loader2 size={14} className="animate-spin" /> : <DownloadCloud size={14} />}
                  label="Restore from Cold Storage"
                  onClick={doRestore}
                  disabled={busy}
                />
              )}
              {status === 'transferring' && (
                <div className="flex items-center gap-2 px-3 py-1.5 text-xs text-amber-300">
                  <Loader2 size={13} className="animate-spin" /> Transfer in progress…
                </div>
              )}
            </>
          ) : (
            <div className="px-3 py-1.5 space-y-1">
              <p className="text-[11px] text-zinc-500 mb-1">Archive to which server?</p>
              {peers.map((p) => (
                <button
                  key={p.id}
                  onClick={() => doArchive(p.id)}
                  disabled={busy}
                  className="flex w-full items-center gap-2 rounded-md bg-zinc-800/70 px-2 py-1.5 text-left text-xs text-zinc-200 hover:bg-zinc-700 disabled:opacity-50"
                >
                  <Cloud size={12} className="shrink-0" />
                  <span className="truncate">{p.name}</span>
                </button>
              ))}
              <button
                onClick={() => setShowPeers(false)}
                className="text-[11px] text-zinc-500 hover:text-zinc-300"
              >
                Cancel
              </button>
            </div>
          )}
          {error && <p className="px-3 py-1 text-[11px] text-red-400">{error}</p>}
        </>
      )}

      <div className="my-1 border-t border-zinc-800" />
      <MenuItem
        icon={<Trash2 size={14} />}
        label="Remove from Library"
        danger
        onClick={() => { onDelete(); onClose(); }}
      />
    </div>
  );
}

function MenuItem({
  icon,
  label,
  onClick,
  danger = false,
  disabled = false,
}: {
  icon: React.ReactNode;
  label: string;
  onClick: () => void;
  danger?: boolean;
  disabled?: boolean;
}) {
  return (
    <button
      onClick={onClick}
      disabled={disabled}
      className={`w-full flex items-center gap-2.5 px-3 py-1.5 text-left transition-colors disabled:opacity-50 ${
        danger
          ? 'text-red-400 hover:bg-red-500/10'
          : 'text-zinc-200 hover:bg-zinc-700/60'
      }`}
    >
      {icon}
      {label}
    </button>
  );
}

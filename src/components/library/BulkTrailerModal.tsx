import { useEffect, useMemo, useRef, useState } from 'react';
import { Check, Download, AlertTriangle, Loader2, Video, X, ListVideo } from 'lucide-react';
import { api } from '../../api';
import { useLibraryStore } from '../../store';
import { clearTrailerPathCache } from '../../hooks/useFocusedTrailer';
import { Modal } from '../ui/Modal';
import { Button } from '../ui/Button';
import { TrailerPickerModal } from './TrailerPickerModal';
import type { Game } from '../../types';

type ItemStatus =
  | { kind: 'pending' }
  | { kind: 'in_progress' }
  | { kind: 'done'; path: string }
  | { kind: 'skipped' }
  | { kind: 'failed'; error: string };

interface BulkItem {
  game: Game;
  status: ItemStatus;
}

interface BulkTrailerModalProps {
  open: boolean;
  onClose: () => void;
}

/**
 * Bulk-download trailers for every game in the library that doesn't
 * already have one. Goes through games serially (so one slow request
 * doesn't starve the others on shared bandwidth) and renders a live
 * progress list — pending / downloading / done / skipped / failed —
 * so the user can see exactly what's happening.
 *
 * Cancellation is cooperative: once `cancelled` flips, the next
 * iteration of the loop bails out instead of starting a new download.
 * In-flight `yt-dlp` calls aren't killed (Tauri commands don't expose
 * cancellation) — closing this modal mid-download lets the current
 * one finish, then stops.
 */
export function BulkTrailerModal({ open, onClose }: BulkTrailerModalProps) {
  const games = useLibraryStore((s) => s.games);

  const [items, setItems] = useState<BulkItem[]>([]);
  const [running, setRunning] = useState(false);
  const [done, setDone] = useState(false);
  const [forceRedownload, setForceRedownload] = useState(false);
  const cancelledRef = useRef(false);
  // Which game's picker is open (null = none)
  const [pickerGame, setPickerGame] = useState<Game | null>(null);

  // Build the working list each time the modal opens. Sorted by title
  // so the user can scan the running view easily.
  useEffect(() => {
    if (!open) return;
    cancelledRef.current = false;
    setRunning(false);
    setDone(false);
    setForceRedownload(false);
    setItems(
      [...games]
        .sort((a, b) => a.title.localeCompare(b.title))
        .map((g) => ({ game: g, status: { kind: 'pending' as const } }))
    );
  }, [open, games]);

  const stats = useMemo(() => {
    let pending = 0,
      downloading = 0,
      d = 0,
      skipped = 0,
      failed = 0;
    for (const it of items) {
      if (it.status.kind === 'pending') pending++;
      else if (it.status.kind === 'in_progress') downloading++;
      else if (it.status.kind === 'done') d++;
      else if (it.status.kind === 'skipped') skipped++;
      else if (it.status.kind === 'failed') failed++;
    }
    return { pending, downloading, done: d, skipped, failed, total: items.length };
  }, [items]);

  const updateItem = (gameId: string, status: ItemStatus) => {
    setItems((prev) =>
      prev.map((it) => (it.game.id === gameId ? { ...it, status } : it))
    );
  };

  const start = async () => {
    setRunning(true);
    setDone(false);
    cancelledRef.current = false;

    // Snapshot once so newly-added games during the run don't upset
    // the progress list.
    const queue = [...items];

    for (const item of queue) {
      if (cancelledRef.current) break;
      const { game } = item;

      // When force-redownload is OFF, skip games that already have a trailer.
      if (!forceRedownload) {
        try {
          const existing = await api.trailers.path(game.id);
          if (existing) {
            updateItem(game.id, { kind: 'skipped' });
            continue;
          }
        } catch {
          // Path probe failures shouldn't stop the run; just attempt the download.
        }
      }

      updateItem(game.id, { kind: 'in_progress' });
      try {
        const path = await api.trailers.download(game.id);
        updateItem(game.id, { kind: 'done', path });
      } catch (err: unknown) {
        const msg = err instanceof Error ? err.message : String(err);
        updateItem(game.id, { kind: 'failed', error: msg });
      }
    }

    // Drop the cached "no trailer" entries so newly downloaded files
    // show up the next time the user focuses a card.
    clearTrailerPathCache();

    setRunning(false);
    setDone(true);
  };

  const cancel = () => {
    cancelledRef.current = true;
  };

  return (
  <>
    <Modal open={open} onClose={onClose} title="Download Trailers" size="xl">
      <div className="space-y-4">
        <p className="text-sm text-zinc-400">
          XandStation will search YouTube for each game's official trailer using
          yt-dlp and store it in the trailer cache. Once downloaded, trailers
          play automatically when you focus a game in Big Picture for 5 seconds.
        </p>

        {/* Force re-download toggle */}
        <label className="flex items-center gap-3 cursor-pointer select-none">
          <div
            className={[
              'relative w-9 h-5 rounded-full transition-colors duration-200',
              forceRedownload ? 'bg-violet-500' : 'bg-zinc-700',
              running ? 'opacity-40 pointer-events-none' : '',
            ].join(' ')}
            onClick={() => !running && setForceRedownload((v) => !v)}
            role="switch"
            aria-checked={forceRedownload}
            tabIndex={0}
            onKeyDown={(e) => {
              if ((e.key === ' ' || e.key === 'Enter') && !running) {
                e.preventDefault();
                setForceRedownload((v) => !v);
              }
            }}
          >
            <span
              className={[
                'absolute top-0.5 left-0.5 w-4 h-4 rounded-full bg-white shadow transition-transform duration-200',
                forceRedownload ? 'translate-x-4' : '',
              ].join(' ')}
            />
          </div>
          <div>
            <span className="text-sm text-zinc-200">Force re-download existing trailers</span>
            <p className="text-xs text-zinc-500">
              {forceRedownload
                ? 'All games will be re-downloaded, replacing any cached files.'
                : 'Games that already have a trailer will be skipped.'}
            </p>
          </div>
        </label>

        <SummaryBar stats={stats} running={running} done={done} />

        <div className="border border-zinc-800 rounded-xl bg-zinc-950/40 max-h-80 overflow-y-auto">
          <ul>
            {items.map(({ game, status }) => (
              <li
                key={game.id}
                className="flex items-center gap-3 px-3 py-2 border-b border-zinc-900 last:border-b-0"
              >
                <StatusIcon status={status} />
                <div className="min-w-0 flex-1">
                  <div className="text-sm text-zinc-100 truncate">{game.title}</div>
                  {status.kind === 'failed' && (
                    <div className="text-xs text-red-400 truncate" title={status.error}>
                      {status.error}
                    </div>
                  )}
                  {status.kind === 'skipped' && (
                    <div className="text-xs text-zinc-500">Already downloaded</div>
                  )}
                </div>
                <div className="flex items-center gap-2 shrink-0">
                  {/* "Pick" button: always visible, lets user manually choose a video */}
                  <button
                    type="button"
                    title="Pick a specific video from YouTube search results"
                    onClick={() => setPickerGame(game)}
                    className="flex items-center gap-1 text-[11px] text-violet-400 hover:text-violet-300 transition-colors px-1.5 py-1 rounded-lg hover:bg-violet-900/20"
                  >
                    <ListVideo size={12} />
                    Pick
                  </button>
                  <span className="text-[10px] uppercase tracking-wider text-zinc-500">
                    {labelFor(status)}
                  </span>
                </div>
              </li>
            ))}
            {items.length === 0 && (
              <li className="px-4 py-6 text-center text-sm text-zinc-500">
                No games in library yet. Add games to download trailers.
              </li>
            )}
          </ul>
        </div>

        <div className="flex gap-3 items-center pt-1">
          {!running && !done && (
            <Button onClick={start} disabled={items.length === 0}>
              <Download size={14} className="mr-2" />
              Start
            </Button>
          )}
          {running && (
            <Button variant="secondary" onClick={cancel}>
              <X size={14} className="mr-2" />
              Stop after current
            </Button>
          )}
          {done && (
            <Button onClick={start}>
              <Download size={14} className="mr-2" />
              Run again
            </Button>
          )}
          <Button variant="secondary" onClick={onClose} className="ml-auto">
            Close
          </Button>
        </div>
      </div>
    </Modal>

    {/* Per-game video picker (opened via the "Pick" button in each row) */}
    {pickerGame && (
      <TrailerPickerModal
        open={!!pickerGame}
        onClose={() => setPickerGame(null)}
        game={pickerGame}
        onDownloaded={() => {
          setItems((prev) =>
            prev.map((item) =>
              item.game.id === pickerGame!.id
                ? { ...item, status: { kind: 'done' as const, path: '' } }
                : item
            )
          );
          setPickerGame(null);
        }}
      />
    )}
  </>
  );
}


// ---------------------------------------------------------------------------
// Sub-components
// ---------------------------------------------------------------------------

function SummaryBar({
  stats,
  running,
  done,
}: {
  stats: {
    pending: number;
    downloading: number;
    done: number;
    skipped: number;
    failed: number;
    total: number;
  };
  running: boolean;
  done: boolean;
}) {
  const finished = stats.done + stats.skipped + stats.failed;
  const pct = stats.total === 0 ? 0 : Math.round((finished / stats.total) * 100);

  return (
    <div>
      <div className="flex items-center justify-between text-xs text-zinc-400 mb-1.5">
        <span className="flex items-center gap-2">
          {running && <Loader2 size={12} className="animate-spin text-violet-300" />}
          {done && <Check size={12} className="text-emerald-400" />}
          {!running && !done && <Video size={12} className="text-zinc-500" />}
          <span>
            {finished} of {stats.total} processed
          </span>
        </span>
        <span className="tabular-nums">{pct}%</span>
      </div>
      <div className="h-1.5 rounded-full bg-zinc-800 overflow-hidden">
        <div
          className="h-full bg-gradient-to-r from-violet-500 to-fuchsia-500 transition-all duration-300"
          style={{ width: `${pct}%` }}
        />
      </div>
      {(stats.failed > 0 || stats.skipped > 0) && (
        <div className="flex items-center gap-3 mt-1.5 text-[11px] text-zinc-500">
          {stats.done > 0 && (
            <span className="text-emerald-400">{stats.done} downloaded</span>
          )}
          {stats.skipped > 0 && <span>{stats.skipped} skipped</span>}
          {stats.failed > 0 && (
            <span className="text-red-400">{stats.failed} failed</span>
          )}
        </div>
      )}
    </div>
  );
}

function StatusIcon({ status }: { status: ItemStatus }) {
  const cls = 'shrink-0 w-7 h-7 rounded-full flex items-center justify-center';
  switch (status.kind) {
    case 'pending':
      return <span className={`${cls} bg-zinc-800 text-zinc-500`}>·</span>;
    case 'in_progress':
      return (
        <span className={`${cls} bg-violet-500/20 text-violet-300`}>
          <Loader2 size={14} className="animate-spin" />
        </span>
      );
    case 'done':
      return (
        <span className={`${cls} bg-emerald-500/20 text-emerald-300`}>
          <Check size={14} />
        </span>
      );
    case 'skipped':
      return (
        <span className={`${cls} bg-zinc-700/40 text-zinc-400`}>
          <Check size={14} />
        </span>
      );
    case 'failed':
      return (
        <span className={`${cls} bg-red-500/20 text-red-300`}>
          <AlertTriangle size={14} />
        </span>
      );
  }
}

function labelFor(status: ItemStatus): string {
  switch (status.kind) {
    case 'pending':
      return 'Pending';
    case 'in_progress':
      return 'Downloading';
    case 'done':
      return 'Done';
    case 'skipped':
      return 'Cached';
    case 'failed':
      return 'Failed';
  }
}

import { useEffect, useMemo, useRef, useState } from 'react';
import { Check, Download, AlertTriangle, Loader2, ImageIcon, X } from 'lucide-react';
import { api } from '../../api';
import { useLibraryStore } from '../../store';
import { Modal } from '../ui/Modal';
import { Button } from '../ui/Button';
import type { AutoFetchResult, Game } from '../../types';

type ItemStatus =
  | { kind: 'pending' }
  | { kind: 'in_progress' }
  | { kind: 'done'; provider: string; matchedTitle: string }
  | { kind: 'skipped' }
  | { kind: 'failed'; error: string };

interface BulkItem {
  game: Game;
  status: ItemStatus;
}

interface BulkMetadataModalProps {
  open: boolean;
  onClose: () => void;
}

export function BulkMetadataModal({ open, onClose }: BulkMetadataModalProps) {
  const games = useLibraryStore((s) => s.games);
  const loadGames = useLibraryStore((s) => s.loadGames);

  const [items, setItems] = useState<BulkItem[]>([]);
  const [running, setRunning] = useState(false);
  const [done, setDone] = useState(false);
  const [forceRefetch, setForceRefetch] = useState(false);
  const cancelledRef = useRef(false);

  useEffect(() => {
    if (!open) return;
    cancelledRef.current = false;
    setRunning(false);
    setDone(false);
    setForceRefetch(false);
    setItems(
      [...games]
        .sort((a, b) => a.title.localeCompare(b.title))
        .map((g) => ({ game: g, status: { kind: 'pending' as const } }))
    );
  }, [open, games]);

  const stats = useMemo(() => {
    let pending = 0,
      fetching = 0,
      d = 0,
      skipped = 0,
      failed = 0;
    for (const it of items) {
      if (it.status.kind === 'pending') pending++;
      else if (it.status.kind === 'in_progress') fetching++;
      else if (it.status.kind === 'done') d++;
      else if (it.status.kind === 'skipped') skipped++;
      else if (it.status.kind === 'failed') failed++;
    }
    return { pending, fetching, done: d, skipped, failed, total: items.length };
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

    const queue = [...items];

    for (const item of queue) {
      if (cancelledRef.current) break;
      const { game } = item;

      updateItem(game.id, { kind: 'in_progress' });
      try {
        const result: AutoFetchResult = await api.metadata.autoFetch(game.id, forceRefetch);

        if (result.status === 'skipped') {
          updateItem(game.id, { kind: 'skipped' });
        } else if (result.status === 'applied') {
          updateItem(game.id, {
            kind: 'done',
            provider: result.provider ?? 'unknown',
            matchedTitle: result.matched_title ?? game.title,
          });
        } else {
          updateItem(game.id, {
            kind: 'failed',
            error: result.error ?? 'No match found',
          });
        }
      } catch (err: unknown) {
        const msg = err instanceof Error ? err.message : String(err);
        updateItem(game.id, { kind: 'failed', error: msg });
      }
    }

    loadGames().catch(() => {});

    setRunning(false);
    setDone(true);
  };

  const cancel = () => {
    cancelledRef.current = true;
  };

  return (
    <Modal open={open} onClose={onClose} title="Download Metadata" size="xl">
      <div className="space-y-4">
        <p className="text-sm text-zinc-400">
          Automatically search Steam and Wikipedia for each game and download
          cover images, hero backgrounds, descriptions, genres, and more.
          No API key required.
        </p>

        <div className="bg-emerald-950/30 border border-emerald-800/40 rounded-xl px-3 py-2 text-xs text-emerald-200">
          Works with PC games, emulated/retro games, and console titles.
          Steam is tried first for best image quality, with Wikipedia as fallback.
        </div>

        {/* Force re-fetch toggle */}
        <label className="flex items-center gap-3 cursor-pointer select-none">
          <div
            className={[
              'relative w-9 h-5 rounded-full transition-colors duration-200',
              forceRefetch ? 'bg-violet-500' : 'bg-zinc-700',
              running ? 'opacity-40 pointer-events-none' : '',
            ].join(' ')}
            onClick={() => !running && setForceRefetch((v) => !v)}
            role="switch"
            aria-checked={forceRefetch}
            tabIndex={0}
            onKeyDown={(e) => {
              if ((e.key === ' ' || e.key === 'Enter') && !running) {
                e.preventDefault();
                setForceRefetch((v) => !v);
              }
            }}
          >
            <span
              className={[
                'absolute top-0.5 left-0.5 w-4 h-4 rounded-full bg-white shadow transition-transform duration-200',
                forceRefetch ? 'translate-x-4' : '',
              ].join(' ')}
            />
          </div>
          <div>
            <span className="text-sm text-zinc-200">Force re-fetch existing metadata</span>
            <p className="text-xs text-zinc-500">
              {forceRefetch
                ? 'All games will be reset and re-fetched from scratch, replacing all existing metadata.'
                : 'Games that already have a cover image will be skipped.'}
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
                  {status.kind === 'done' && (
                    <div className="text-xs text-emerald-400 truncate">
                      via {status.provider}{status.matchedTitle !== game.title ? ` — "${status.matchedTitle}"` : ''}
                    </div>
                  )}
                  {status.kind === 'failed' && (
                    <div className="text-xs text-red-400 truncate" title={status.error}>
                      {status.error}
                    </div>
                  )}
                  {status.kind === 'skipped' && (
                    <div className="text-xs text-zinc-500">Already has metadata</div>
                  )}
                </div>
                <span className="text-[10px] uppercase tracking-wider text-zinc-500 shrink-0">
                  {labelFor(status)}
                </span>
              </li>
            ))}
            {items.length === 0 && (
              <li className="px-4 py-6 text-center text-sm text-zinc-500">
                No games in library yet. Add games first.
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
    fetching: number;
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
          {!running && !done && <ImageIcon size={12} className="text-zinc-500" />}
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
            <span className="text-emerald-400">{stats.done} fetched</span>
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
      return 'Fetching';
    case 'done':
      return 'Done';
    case 'skipped':
      return 'Cached';
    case 'failed':
      return 'Failed';
  }
}

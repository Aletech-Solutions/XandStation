import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { AnimatePresence, motion } from 'framer-motion';
import {
  Activity,
  Check,
  ChevronRight,
  ClipboardCopy,
  FolderOpen,
  Gamepad2,
  RefreshCw,
  Search,
  Trash2,
  X,
} from 'lucide-react';
import { api } from '../../api';
import { useInputStore } from '../../store/input';
import type { DiagEvent, PhysicalController } from '../../types';
import { DeviceGlyph } from './InputDevice';

const CATEGORIES = ['pads', 'input', 'plan', 'layer', 'emulator', 'launch', 'session'] as const;

const CATEGORY_STYLE: Record<string, string> = {
  pads: 'bg-sky-500/15 text-sky-300',
  input: 'bg-zinc-500/15 text-zinc-300',
  plan: 'bg-violet-500/15 text-violet-300',
  layer: 'bg-emerald-500/15 text-emerald-300',
  emulator: 'bg-fuchsia-500/15 text-fuchsia-300',
  launch: 'bg-amber-500/15 text-amber-300',
  session: 'bg-teal-500/15 text-teal-300',
};

const LEVEL_STYLE: Record<DiagEvent['level'], string> = {
  debug: 'text-zinc-500',
  info: 'text-zinc-200',
  warn: 'text-amber-300',
  error: 'text-red-400',
};

const MAX_EVENTS = 2000;

function time(ts: string) {
  // "2026-11-26T14:03:12.345-03:00" → "14:03:12.345"
  const t = ts.split('T')[1] ?? ts;
  return t.slice(0, 12);
}

function padFamily(p: PhysicalController) {
  return p.kind === 'xbox' ? 'xbox' : 'playstation';
}

function hex(n?: number | null) {
  return n == null ? '—' : n.toString(16).toUpperCase().padStart(4, '0');
}

/** One event row; click to expand its data. */
function EventRow({ e }: { e: DiagEvent }) {
  const [open, setOpen] = useState(false);
  const hasData = e.data !== undefined && e.data !== null;
  return (
    <div className="border-b border-white/5 last:border-0">
      <button
        type="button"
        onClick={() => hasData && setOpen((o) => !o)}
        className={`w-full flex items-start gap-2 px-3 py-1.5 text-left text-xs ${hasData ? 'hover:bg-white/5 cursor-pointer' : 'cursor-default'}`}
      >
        <span className="font-mono text-[10px] text-zinc-500 pt-0.5 shrink-0 w-[78px]">{time(e.ts)}</span>
        <span className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium ${CATEGORY_STYLE[e.category] ?? 'bg-zinc-700 text-zinc-300'}`}>
          {e.category}
        </span>
        <span className={`flex-1 min-w-0 break-words ${LEVEL_STYLE[e.level]}`}>{e.message}</span>
        {hasData && (
          <ChevronRight size={13} className={`shrink-0 mt-0.5 text-zinc-500 transition-transform ${open ? 'rotate-90' : ''}`} />
        )}
      </button>
      {open && hasData && (
        <pre className="mx-3 mb-2 max-h-72 overflow-auto rounded-lg bg-black/40 p-2 text-[10px] leading-relaxed text-zinc-300 font-mono whitespace-pre-wrap break-all">
          {JSON.stringify(e.data, null, 2)}
        </pre>
      )}
    </div>
  );
}

/**
 * Controller diagnostics: connected pads, a live event log (detection,
 * launch plan, virtual pad, emulator setup, session stats) and an optional
 * input monitor. Everything is local; "Copy report" puts a JSON snapshot on
 * the clipboard to paste into a bug report.
 */
export function DiagnosticsPanel() {
  const open = useInputStore((s) => s.diagOpen);
  const setOpen = useInputStore((s) => s.setDiagOpen);

  const [events, setEvents] = useState<DiagEvent[]>([]);
  const [pads, setPads] = useState<PhysicalController[]>([]);
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  const [query, setQuery] = useState('');
  const [problemsOnly, setProblemsOnly] = useState(false);
  const [monitor, setMonitor] = useState(false);
  const [follow, setFollow] = useState(true);
  const [copied, setCopied] = useState(false);
  const [logDir, setLogDir] = useState<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const refreshPads = useCallback(() => {
    api.controllers.listDevices().then(setPads).catch(console.error);
  }, []);

  // Global shortcut: Ctrl+Shift+D toggles the panel.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 'd') {
        e.preventDefault();
        setOpen(!useInputStore.getState().diagOpen);
      } else if (e.key === 'Escape' && useInputStore.getState().diagOpen) {
        setOpen(false);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [setOpen]);

  // Load history + subscribe while open.
  useEffect(() => {
    if (!open) return;
    let unlisten: (() => void) | undefined;
    let alive = true;
    api.controllers
      .diagRecent(null, MAX_EVENTS)
      .then((ev) => alive && setEvents(ev))
      .catch(console.error);
    api.controllers.diagLogDir().then(setLogDir).catch(() => setLogDir(null));
    refreshPads();
    listen<DiagEvent>('diag-event', (msg) => {
      setEvents((prev) => {
        const next = prev.length >= MAX_EVENTS ? prev.slice(prev.length - MAX_EVENTS + 1) : prev.slice();
        next.push(msg.payload);
        return next;
      });
      if (msg.payload.category === 'pads') refreshPads();
    }).then((fn) => {
      if (alive) unlisten = fn;
      else fn();
    });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [open, refreshPads]);

  // Input monitor follows the toggle and always turns off when closed.
  useEffect(() => {
    api.controllers.diagSetInputMonitor(open && monitor).catch(console.error);
  }, [open, monitor]);

  const visible = useMemo(() => {
    const q = query.trim().toLowerCase();
    return events.filter((e) => {
      if (hidden.has(e.category)) return false;
      if (problemsOnly && e.level !== 'warn' && e.level !== 'error') return false;
      if (!q) return true;
      return e.message.toLowerCase().includes(q) || JSON.stringify(e.data ?? '').toLowerCase().includes(q);
    });
  }, [events, hidden, query, problemsOnly]);

  // Newest at the bottom; keep scrolled there while following.
  useEffect(() => {
    if (follow && listRef.current) listRef.current.scrollTop = listRef.current.scrollHeight;
  }, [visible, follow]);

  const counts = useMemo(() => {
    const c: Record<string, number> = {};
    for (const e of events) c[e.category] = (c[e.category] ?? 0) + 1;
    return c;
  }, [events]);
  const problems = events.filter((e) => e.level === 'warn' || e.level === 'error').length;

  const toggleCat = (c: string) =>
    setHidden((h) => {
      const n = new Set(h);
      if (n.has(c)) n.delete(c);
      else n.add(c);
      return n;
    });

  const copyReport = async () => {
    try {
      const report = await api.controllers.diagReport();
      await navigator.clipboard.writeText(JSON.stringify(report, null, 2));
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2000);
    } catch (e) {
      console.error('[diag] report failed', e);
    }
  };

  const clear = async () => {
    await api.controllers.diagClear().catch(console.error);
    setEvents([]);
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="fixed inset-0 z-[10000] flex items-center justify-center bg-black/60 backdrop-blur-sm p-4"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          onClick={() => setOpen(false)}
        >
          <motion.div
            className="relative flex flex-col w-full max-w-4xl h-[85vh] rounded-2xl border border-white/10 bg-zinc-950/95 shadow-2xl overflow-hidden"
            initial={{ y: 20, scale: 0.98 }}
            animate={{ y: 0, scale: 1 }}
            exit={{ y: 20, scale: 0.98 }}
            transition={{ type: 'spring', stiffness: 380, damping: 32 }}
            onClick={(e) => e.stopPropagation()}
          >
            {/* Header */}
            <div className="flex items-center gap-3 px-4 py-3 border-b border-white/10">
              <Activity size={18} className="text-violet-400" />
              <div className="flex-1 min-w-0">
                <h2 className="text-sm font-semibold text-zinc-100">Controller diagnostics</h2>
                <p className="text-[11px] text-zinc-500 truncate">
                  Stays on this PC. Ctrl+Shift+D opens this anywhere.
                </p>
              </div>
              <button
                type="button"
                onClick={copyReport}
                className="flex items-center gap-1.5 rounded-lg bg-violet-600 hover:bg-violet-500 px-3 py-1.5 text-xs font-medium text-white"
                title="Copy settings, pads, drivers and the last 200 events as JSON"
              >
                {copied ? <Check size={14} /> : <ClipboardCopy size={14} />}
                {copied ? 'Copied' : 'Copy report'}
              </button>
              {logDir && (
                <button
                  type="button"
                  onClick={() => revealItemInDir(logDir).catch(console.error)}
                  className="flex items-center gap-1.5 rounded-lg bg-zinc-800 hover:bg-zinc-700 px-3 py-1.5 text-xs text-zinc-200"
                  title={logDir}
                >
                  <FolderOpen size={14} /> Log files
                </button>
              )}
              <button
                type="button"
                onClick={() => setOpen(false)}
                className="rounded-lg p-1.5 text-zinc-400 hover:bg-white/10 hover:text-zinc-100"
                aria-label="Close"
              >
                <X size={16} />
              </button>
            </div>

            {/* Connected pads */}
            <div className="px-4 py-3 border-b border-white/10">
              <div className="flex items-center justify-between mb-2">
                <p className="text-[11px] font-medium uppercase tracking-wide text-zinc-400">
                  Connected controllers ({pads.length})
                </p>
                <div className="flex items-center gap-3">
                  <label className="flex items-center gap-2 text-xs text-zinc-300 cursor-pointer select-none">
                    <input
                      type="checkbox"
                      className="accent-violet-500"
                      checked={monitor}
                      onChange={(e) => setMonitor(e.target.checked)}
                    />
                    Log button presses
                  </label>
                  <button
                    type="button"
                    onClick={refreshPads}
                    className="text-zinc-400 hover:text-zinc-100"
                    title="Re-scan controllers"
                  >
                    <RefreshCw size={14} />
                  </button>
                </div>
              </div>
              {pads.length === 0 ? (
                <p className="text-xs text-zinc-500">
                  No controller detected. Plug one in or turn it on — it shows up here and in the log as soon as Windows sees it.
                </p>
              ) : (
                <div className="flex flex-wrap gap-2">
                  {pads.map((p) => (
                    <div key={p.id} className="flex items-center gap-2 rounded-xl bg-zinc-900 border border-white/10 px-3 py-2">
                      <DeviceGlyph device={padFamily(p)} size={16} />
                      <div className="leading-tight">
                        <p className="text-xs text-zinc-100">{p.name}</p>
                        <p className="text-[10px] font-mono text-zinc-500">
                          {p.kind} · VID {hex(p.vendor_id)} PID {hex(p.product_id)} · {p.id}
                        </p>
                        {p.via === 'xinput' && (
                          <p className="text-[10px] text-amber-300">
                            Only visible through XInput — XandStation can&apos;t read its buttons (HidHide?)
                          </p>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* Filters */}
            <div className="flex flex-wrap items-center gap-1.5 px-4 py-2 border-b border-white/10">
              {CATEGORIES.map((c) => (
                <button
                  key={c}
                  type="button"
                  onClick={() => toggleCat(c)}
                  className={`rounded-md px-2 py-1 text-[11px] font-medium transition-opacity ${CATEGORY_STYLE[c]} ${hidden.has(c) ? 'opacity-30' : ''}`}
                >
                  {c} <span className="opacity-60">{counts[c] ?? 0}</span>
                </button>
              ))}
              <button
                type="button"
                onClick={() => setProblemsOnly((v) => !v)}
                className={`rounded-md px-2 py-1 text-[11px] font-medium ${problemsOnly ? 'bg-amber-500/25 text-amber-200' : 'bg-zinc-800 text-zinc-400'}`}
              >
                Problems only <span className="opacity-60">{problems}</span>
              </button>
              <div className="flex-1" />
              <div className="flex items-center gap-1.5 rounded-lg bg-zinc-900 border border-white/10 px-2 py-1">
                <Search size={12} className="text-zinc-500" />
                <input
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder="Search"
                  className="w-36 bg-transparent text-xs text-zinc-200 placeholder-zinc-600 focus:outline-none"
                />
              </div>
              <button
                type="button"
                onClick={clear}
                className="rounded-lg p-1.5 text-zinc-500 hover:bg-white/10 hover:text-zinc-200"
                title="Clear the list (log files are kept)"
              >
                <Trash2 size={14} />
              </button>
            </div>

            {/* Events */}
            <div
              ref={listRef}
              className="flex-1 overflow-y-auto"
              onScroll={(e) => {
                const el = e.currentTarget;
                setFollow(el.scrollHeight - el.scrollTop - el.clientHeight < 40);
              }}
            >
              {visible.length === 0 ? (
                <div className="flex h-full flex-col items-center justify-center gap-2 text-zinc-500">
                  <Gamepad2 size={28} />
                  <p className="text-xs">
                    {events.length === 0 ? 'Nothing logged yet. Connect a pad or press Play.' : 'No events match the filters.'}
                  </p>
                </div>
              ) : (
                visible.map((e) => <EventRow key={e.seq} e={e} />)
              )}
            </div>
            {!follow && (
              <button
                type="button"
                onClick={() => setFollow(true)}
                className="absolute bottom-6 left-1/2 -translate-x-1/2 rounded-full bg-violet-600 px-3 py-1 text-xs text-white shadow-lg"
              >
                Jump to latest
              </button>
            )}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

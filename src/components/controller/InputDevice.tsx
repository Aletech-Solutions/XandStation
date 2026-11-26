import { useCallback, useEffect, useRef, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { AlertTriangle, Check, Gamepad2, Keyboard, Sparkles } from 'lucide-react';
import { api } from '../../api';
import { detectKind } from '../../hooks/useController';
import {
  INPUT_DEVICE_LABEL,
  INPUT_DEVICE_ORDER,
  INPUT_DEVICE_SHORT,
  useInputStore,
} from '../../store/input';
import type { InputDevice, InputPlan } from '../../types';

// ---------------------------------------------------------------------------
// Glyphs (generic shapes, no brand logos)
// ---------------------------------------------------------------------------

export function DeviceGlyph({ device, size = 16 }: { device: InputDevice; size?: number }) {
  if (device === 'keyboard') return <Keyboard size={size} />;
  if (device === 'auto') return <Sparkles size={size} />;
  if (device === 'xbox') {
    // Round pad face with a diagonal cross.
    return (
      <svg width={size} height={size} viewBox="0 0 24 24" fill="none" aria-hidden>
        <circle cx="12" cy="12" r="9.5" stroke="currentColor" strokeWidth="2" />
        <path d="M8 8l8 8M16 8l-8 8" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" />
      </svg>
    );
  }
  // PlayStation-style face buttons: triangle, circle, cross, square.
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" aria-hidden>
      <path d="M12 2.8l3 5H9z" stroke="currentColor" strokeWidth="1.7" strokeLinejoin="round" />
      <circle cx="18.2" cy="12" r="2.6" stroke="currentColor" strokeWidth="1.7" />
      <path d="M10.2 16.7l3.6 3.6M13.8 16.7l-3.6 3.6" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
      <rect x="3.3" y="9.5" width="5" height="5" rx="0.6" stroke="currentColor" strokeWidth="1.7" />
    </svg>
  );
}

// ---------------------------------------------------------------------------
// Hooks
// ---------------------------------------------------------------------------

export interface PadFamilies {
  xbox: boolean;
  playstation: boolean;
}

function readFamilies(): PadFamilies {
  const out: PadFamilies = { xbox: false, playstation: false };
  if (typeof navigator === 'undefined' || !navigator.getGamepads) return out;
  for (const gp of Array.from(navigator.getGamepads())) {
    if (!gp) continue;
    const k = detectKind(gp.id);
    if (k === 'xbox') out.xbox = true;
    else if (k === 'playstation') out.playstation = true;
  }
  return out;
}

/** Which controller families the webview can see right now. Polls lightly
 *  because the Gamepad API only reports pads after their first input. */
export function usePadFamilies(): PadFamilies {
  const [fam, setFam] = useState<PadFamilies>(readFamilies);
  useEffect(() => {
    // Backend view (Windows.Gaming.Input + XInput): sees pads before their
    // first button press, which the browser Gamepad API doesn't.
    let backend: PadFamilies = { xbox: false, playstation: false };
    let alive = true;
    const update = () =>
      setFam((prev) => {
        const web = readFamilies();
        const next = { xbox: web.xbox || backend.xbox, playstation: web.playstation || backend.playstation };
        return prev.xbox === next.xbox && prev.playstation === next.playstation ? prev : next;
      });
    const pollBackend = () =>
      api.controllers
        .listDevices()
        .then((pads) => {
          if (!alive) return;
          backend = {
            xbox: pads.some((p) => p.kind === 'xbox'),
            playstation: pads.some((p) => p.kind !== 'xbox'),
          };
          update();
        })
        .catch(() => undefined);
    pollBackend();
    const backendId = window.setInterval(pollBackend, 4000);
    window.addEventListener('gamepadconnected', update);
    window.addEventListener('gamepaddisconnected', update);
    const id = window.setInterval(update, 2000);
    return () => {
      alive = false;
      window.removeEventListener('gamepadconnected', update);
      window.removeEventListener('gamepaddisconnected', update);
      window.clearInterval(id);
      window.clearInterval(backendId);
    };
  }, []);
  return fam;
}

/** Ensure controller settings are loaded once. */
export function useInputSettings() {
  const settings = useInputStore((s) => s.settings);
  const load = useInputStore((s) => s.load);
  useEffect(() => {
    if (!settings) load();
  }, [settings, load]);
  return settings;
}

/** Backend plan preview for `gameId` (null = the general plan). Refreshes
 *  when settings change or pads are plugged/unplugged. */
export function useInputPlan(gameId: string | null | undefined): InputPlan | null {
  const revision = useInputStore((s) => s.revision);
  const fam = usePadFamilies();
  const [plan, setPlan] = useState<InputPlan | null>(null);
  useEffect(() => {
    let cancelled = false;
    const t = window.setTimeout(() => {
      api.controllers
        .plan(gameId ?? null)
        .then((p) => !cancelled && setPlan(p))
        .catch(() => !cancelled && setPlan(null));
    }, 150);
    return () => {
      cancelled = true;
      window.clearTimeout(t);
    };
  }, [gameId, revision, fam.xbox, fam.playstation]);
  return plan;
}

function isConnected(device: InputDevice, fam: PadFamilies): boolean {
  if (device === 'xbox') return fam.xbox;
  if (device === 'playstation') return fam.playstation;
  return false;
}

// ---------------------------------------------------------------------------
// Segmented picker (next to Play buttons)
// ---------------------------------------------------------------------------

type Tone = 'desktop' | 'bigpicture';

export function InputDeviceSegmented({
  tone = 'desktop',
  className = '',
  iconsOnly = false,
}: {
  tone?: Tone;
  className?: string;
  /** Glyphs only (labels in tooltips) for narrow sidebars. */
  iconsOnly?: boolean;
}) {
  const settings = useInputSettings();
  const setDevice = useInputStore((s) => s.setDevice);
  const fam = usePadFamilies();
  const current = settings?.input_device ?? 'auto';
  const refs = useRef<(HTMLButtonElement | null)[]>([]);

  const onKey = useCallback(
    (e: React.KeyboardEvent, i: number) => {
      const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
      if (!step) return;
      e.preventDefault();
      e.stopPropagation();
      const n = (i + step + INPUT_DEVICE_ORDER.length) % INPUT_DEVICE_ORDER.length;
      setDevice(INPUT_DEVICE_ORDER[n]);
      refs.current[n]?.focus();
    },
    [setDevice],
  );

  const big = tone === 'bigpicture';
  return (
    <div
      role="radiogroup"
      aria-label="Play with"
      className={[
        'inline-flex w-full rounded-xl p-1 gap-1',
        big ? 'bg-black/40 border border-white/10 backdrop-blur' : 'bg-zinc-900/80 border border-zinc-800',
        className,
      ].join(' ')}
    >
      {INPUT_DEVICE_ORDER.map((d, i) => {
        const active = current === d;
        const connected = isConnected(d, fam);
        return (
          <button
            key={d}
            ref={(el) => {
              refs.current[i] = el;
            }}
            type="button"
            role="radio"
            aria-checked={active}
            tabIndex={active ? 0 : -1}
            title={`${INPUT_DEVICE_LABEL[d]}${connected ? ' — connected' : ''}`}
            onClick={() => setDevice(d)}
            onKeyDown={(e) => onKey(e, i)}
            className={[
              'relative flex-1 min-w-0 flex items-center justify-center gap-1.5 rounded-lg font-semibold transition-colors',
              big ? 'py-2 px-2 text-sm' : 'py-1.5 px-1.5 text-[11px]',
              active
                ? big
                  ? 'bg-white text-zinc-900 shadow'
                  : 'bg-violet-600 text-white shadow'
                : big
                  ? 'text-zinc-300 hover:bg-white/10'
                  : 'text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800',
            ].join(' ')}
          >
            <DeviceGlyph device={d} size={big ? 17 : 14} />
            {iconsOnly ? (
              <span className="sr-only">{INPUT_DEVICE_SHORT[d]}</span>
            ) : (
              <span className="truncate">{INPUT_DEVICE_SHORT[d]}</span>
            )}
            {connected && (
              <span
                className="absolute top-1 right-1 w-1.5 h-1.5 rounded-full bg-emerald-400"
                aria-hidden
              />
            )}
          </button>
        );
      })}
    </div>
  );
}

/** One-line "what happens when you press Play" summary. */
export function InputPlanLine({
  plan,
  tone = 'desktop',
  showDetail = false,
}: {
  plan: InputPlan | null;
  tone?: Tone;
  showDetail?: boolean;
}) {
  if (!plan) return null;
  const big = tone === 'bigpicture';
  const warn = plan.warnings[0];
  return (
    <div className={big ? 'text-sm' : 'text-[11px]'}>
      <div
        className={['flex items-center gap-1.5', big ? 'text-zinc-200' : 'text-zinc-300'].join(' ')}
        title={plan.detail}
      >
        <Gamepad2 size={big ? 15 : 12} className={big ? 'text-emerald-300 shrink-0' : 'text-violet-300 shrink-0'} />
        <span className="truncate">{plan.title}</span>
      </div>
      {showDetail && <p className={['mt-1', big ? 'text-zinc-400' : 'text-zinc-500'].join(' ')}>{plan.detail}</p>}
      {warn && (
        <div className="flex items-start gap-1.5 mt-1 text-amber-300" title={plan.warnings.join('\n')}>
          <AlertTriangle size={big ? 14 : 11} className="shrink-0 mt-0.5" />
          <span className={showDetail ? '' : 'line-clamp-2'}>{warn}</span>
        </div>
      )}
    </div>
  );
}

/** Picker + plan preview, placed right above/below a Play button. */
export function PlayWithBar({
  gameId,
  tone = 'desktop',
  className = '',
  iconsOnly = false,
}: {
  gameId?: string | null;
  tone?: Tone;
  className?: string;
  iconsOnly?: boolean;
}) {
  const plan = useInputPlan(gameId);
  const big = tone === 'bigpicture';
  return (
    <div className={['space-y-1.5', className].join(' ')}>
      <div
        className={[
          'uppercase tracking-wider font-semibold',
          big ? 'text-xs text-zinc-400' : 'text-[10px] text-zinc-500',
        ].join(' ')}
      >
        Play with
      </div>
      <InputDeviceSegmented tone={tone} iconsOnly={iconsOnly} />
      <InputPlanLine plan={plan} tone={iconsOnly ? 'desktop' : tone} />
    </div>
  );
}

// ---------------------------------------------------------------------------
// Settings cards
// ---------------------------------------------------------------------------

const CARD_HINT: Record<InputDevice, string> = {
  keyboard: 'No controller translation.',
  xbox: 'Native XInput, kept as player 1.',
  playstation: 'DualShock 4 / DualSense → Xbox.',
  auto: 'Detect from what is plugged in.',
};

export function InputDeviceCards() {
  const settings = useInputSettings();
  const setDevice = useInputStore((s) => s.setDevice);
  const fam = usePadFamilies();
  const current = settings?.input_device ?? 'auto';

  return (
    <div role="radiogroup" aria-label="Input device" className="grid grid-cols-2 sm:grid-cols-4 gap-2">
      {INPUT_DEVICE_ORDER.map((d) => {
        const active = current === d;
        const connected = isConnected(d, fam);
        return (
          <button
            key={d}
            type="button"
            role="radio"
            aria-checked={active}
            onClick={() => setDevice(d)}
            className={[
              'relative text-left rounded-xl border px-3 py-3 transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-violet-500',
              active
                ? 'bg-violet-600/15 border-violet-500 text-white'
                : 'bg-zinc-900/60 border-zinc-800 text-zinc-300 hover:border-zinc-600',
            ].join(' ')}
          >
            <div className="flex items-center justify-between">
              <span className={active ? 'text-violet-200' : 'text-zinc-400'}>
                <DeviceGlyph device={d} size={22} />
              </span>
              {active && (
                <span className="w-4 h-4 rounded-full bg-violet-500 flex items-center justify-center">
                  <Check size={11} className="text-white" />
                </span>
              )}
            </div>
            <div className="mt-2 text-xs font-semibold leading-tight">{INPUT_DEVICE_LABEL[d]}</div>
            <div className="mt-0.5 text-[10px] text-zinc-500 leading-snug">{CARD_HINT[d]}</div>
            {(d === 'xbox' || d === 'playstation') && (
              <div
                className={[
                  'mt-1.5 inline-flex items-center gap-1 text-[10px]',
                  connected ? 'text-emerald-300' : 'text-zinc-600',
                ].join(' ')}
              >
                <span className={['w-1.5 h-1.5 rounded-full', connected ? 'bg-emerald-400' : 'bg-zinc-700'].join(' ')} />
                {connected ? 'Connected' : 'Not detected'}
              </div>
            )}
          </button>
        );
      })}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Post-launch toast
// ---------------------------------------------------------------------------

/** Shows what the controller layer did right after a launch. Mounted once in App. */
export function LaunchInputToast() {
  const last = useInputStore((s) => s.lastLaunch);
  const clear = useInputStore((s) => s.setLastLaunch);

  useEffect(() => {
    if (!last) return;
    const ms = last.notes.length ? 12000 : 6000;
    const t = window.setTimeout(() => clear(null), ms);
    return () => window.clearTimeout(t);
  }, [last, clear]);

  return (
    <div className="fixed bottom-8 left-1/2 -translate-x-1/2 z-[9999] pointer-events-none">
      <AnimatePresence>
        {last && (
          <motion.div
            key={last.at}
            initial={{ opacity: 0, y: 30 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: 30 }}
            transition={{ type: 'spring', stiffness: 380, damping: 30 }}
            className="pointer-events-auto max-w-md bg-zinc-900/95 backdrop-blur-lg border border-white/10 rounded-2xl px-5 py-3 shadow-2xl"
            onClick={() => clear(null)}
          >
            <div className="flex items-center gap-2.5 text-sm font-medium text-zinc-100">
              <Gamepad2 size={18} className="text-emerald-400 shrink-0" />
              <span className="flex-1">{last.summary}</span>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  useInputStore.getState().setDiagOpen(true);
                  clear(null);
                }}
                className="text-[11px] font-normal text-violet-300 hover:text-violet-200 shrink-0"
              >
                Details
              </button>
            </div>
            {(last.setup ?? []).map((n, i) => (
              <div key={`s${i}`} className="flex items-start gap-2 mt-1.5 text-xs text-emerald-300/90">
                <Check size={13} className="shrink-0 mt-0.5" />
                <span>{n}</span>
              </div>
            ))}
            {last.notes.map((n, i) => (
              <div key={i} className="flex items-start gap-2 mt-1.5 text-xs text-amber-300">
                <AlertTriangle size={13} className="shrink-0 mt-0.5" />
                <span>{n}</span>
              </div>
            ))}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

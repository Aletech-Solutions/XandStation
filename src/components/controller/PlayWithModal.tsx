import { useCallback, useEffect, useMemo, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { AlertTriangle, Info, Loader2, Play, ShieldAlert, X } from 'lucide-react';
import { api } from '../../api';
import { useController, useControllerLock } from '../../hooks/useController';
import { useLibraryStore } from '../../store';
import { INPUT_DEVICE_LABEL, useInputStore } from '../../store/input';
import type { HidHideState, InputDevice, InputPlan, PhysicalController } from '../../types';
import { gameThumbnailUrl } from '../../utils/gameImages';
import { DeviceGlyph } from './InputDevice';

const CHOICES: InputDevice[] = ['keyboard', 'xbox', 'playstation', 'auto'];

const OVERRIDE_LABEL: Record<string, string> = {
  keymap: 'Key mapping',
  always: 'Virtual Xbox 360',
  dinput: 'Virtual DualShock 4',
  ds4windows: 'DS4Windows',
  never: 'Raw input',
};

interface Status {
  tone: 'ok' | 'warn' | 'off';
  text: string;
}

function statusFor(device: InputDevice, pads: PhysicalController[], hh: HidHideState | null): Status {
  if (device === 'keyboard') return { tone: 'ok', text: 'Always available' };
  if (device === 'auto') {
    if (pads.length === 0) return { tone: 'off', text: 'No controller → keyboard' };
    const ps = pads.find((p) => p.kind !== 'xbox');
    return { tone: 'ok', text: `Will use ${ps ? 'PlayStation' : 'Xbox'}` };
  }
  const mine = pads.filter((p) => (device === 'xbox' ? p.kind === 'xbox' : p.kind !== 'xbox'));
  const family = device === 'xbox' ? 'xbox' : 'playstation';
  const hidden =
    hh?.cloak_on === true && hh.xandstation_allowed === false && hh.hidden_families.includes(family);
  if (mine.length === 0) {
    return hidden
      ? { tone: 'warn', text: 'Hidden by HidHide' }
      : { tone: 'off', text: 'Not detected' };
  }
  const p = mine[0];
  if (p.via === 'xinput') return { tone: 'warn', text: 'Connected (XInput only)' };
  return { tone: 'ok', text: p.name.length > 26 ? `${p.name.slice(0, 25)}…` : p.name };
}

const TONE: Record<Status['tone'], string> = {
  ok: 'text-emerald-300',
  warn: 'text-amber-300',
  off: 'text-zinc-500',
};
const DOT: Record<Status['tone'], string> = {
  ok: 'bg-emerald-400',
  warn: 'bg-amber-400',
  off: 'bg-zinc-600',
};

/**
 * "Play with…" — opens when Play is pressed. Pick keyboard, Xbox or
 * PlayStation (or auto), see exactly what XandStation will set up for this
 * game, then play. Mouse, keyboard (←/→, 1–4, Enter, Esc) and gamepad
 * (d-pad, A/Cross, B/Circle) all work.
 */
export function PlayWithModal() {
  const gameId = useInputStore((s) => s.playPrompt);
  const close = useInputStore((s) => s.setPlayPrompt);
  const settings = useInputStore((s) => s.settings);
  const setDevice = useInputStore((s) => s.setDevice);
  const patch = useInputStore((s) => s.patch);
  const touch = useInputStore((s) => s.touch);
  const game = useLibraryStore((s) => s.games.find((g) => g.id === gameId) ?? null);
  const launchGame = useLibraryStore((s) => s.launchGame);
  const loadGames = useLibraryStore((s) => s.loadGames);

  const open = gameId !== null;
  const [choice, setChoice] = useState<InputDevice>('auto');
  const [pads, setPads] = useState<PhysicalController[]>([]);
  const [hh, setHh] = useState<HidHideState | null>(null);
  const [plan, setPlan] = useState<InputPlan | null>(null);
  const [planLoading, setPlanLoading] = useState(false);
  const [dontAsk, setDontAsk] = useState(false);
  const [starting, setStarting] = useState(false);
  const [fixing, setFixing] = useState(false);
  const [fixError, setFixError] = useState('');

  useControllerLock(open);

  // Reset each time it opens.
  useEffect(() => {
    if (!open) return;
    setChoice(settings?.input_device ?? 'auto');
    setDontAsk(false);
    setStarting(false);
    setFixError('');
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps

  // Live pad list while open (backend view: works before any button press).
  useEffect(() => {
    if (!open) return;
    let alive = true;
    const poll = () => {
      api.controllers.listDevices().then((p) => alive && setPads(p)).catch(() => undefined);
    };
    poll();
    api.controllers.hidhideState().then((s) => alive && setHh(s)).catch(() => undefined);
    const id = window.setInterval(poll, 1500);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, [open]);

  const padKey = pads.map((p) => `${p.id}:${p.via}`).join('|');

  // Plan preview for the highlighted choice.
  useEffect(() => {
    if (!gameId) return;
    let alive = true;
    setPlanLoading(true);
    const t = window.setTimeout(() => {
      api.controllers
        .plan(gameId, choice)
        .then((p) => alive && setPlan(p))
        .catch(() => alive && setPlan(null))
        .finally(() => alive && setPlanLoading(false));
    }, 80);
    return () => {
      alive = false;
      window.clearTimeout(t);
    };
  }, [gameId, choice, padKey, game?.controller_translation]);

  const play = useCallback(async () => {
    if (!gameId || starting) return;
    setStarting(true);
    try {
      if (settings?.input_device !== choice) await setDevice(choice);
      if (dontAsk) await patch({ ask_on_play: false });
      close(null);
      await launchGame(gameId, { confirmed: true });
    } finally {
      setStarting(false);
    }
  }, [gameId, starting, settings?.input_device, choice, dontAsk, setDevice, patch, close, launchGame]);

  const move = (dir: 1 | -1) =>
    setChoice((c) => CHOICES[(CHOICES.indexOf(c) + dir + CHOICES.length) % CHOICES.length]);

  useController({
    enabled: open,
    modal: true,
    onAction: (a) => {
      if (a === 'left' || a === 'up') move(-1);
      else if (a === 'right' || a === 'down') move(1);
      else if (a === 'confirm') play();
      else if (a === 'back') close(null);
    },
  });

  // Number keys 1–4 pick directly.
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      const i = Number(e.key) - 1;
      if (i >= 0 && i < CHOICES.length) setChoice(CHOICES[i]);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open]);

  const override = game?.controller_translation && game.controller_translation !== 'default'
    ? game.controller_translation
    : null;

  const useMyChoice = async () => {
    if (!gameId) return;
    await api.controllers.setGameOverride(gameId, 'default').catch(console.error);
    await loadGames();
    touch();
  };

  const showHidHideFix = useMemo(() => {
    if (!hh || hh.cloak_on !== true || hh.xandstation_allowed !== false) return false;
    if (choice === 'xbox') return hh.hidden_families.includes('xbox');
    if (choice === 'playstation') return hh.hidden_families.includes('playstation');
    return hh.hidden_families.length > 0;
  }, [hh, choice]);

  const fixHidHide = async () => {
    setFixing(true);
    setFixError('');
    try {
      setHh(await api.controllers.hidhideAllowXandstation());
      touch();
    } catch (e) {
      setFixError(e instanceof Error ? e.message : String(e));
    } finally {
      setFixing(false);
    }
  };

  const cover = game ? gameThumbnailUrl(game) : undefined;

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="fixed inset-0 z-[9998] flex items-center justify-center bg-black/70 backdrop-blur-md p-4"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          onClick={() => close(null)}
        >
          <motion.div
            role="dialog"
            aria-modal="true"
            aria-label="Choose your controller"
            className="relative w-full max-w-2xl rounded-3xl border border-white/10 bg-zinc-950/95 shadow-2xl overflow-hidden"
            initial={{ y: 24, scale: 0.97, opacity: 0 }}
            animate={{ y: 0, scale: 1, opacity: 1 }}
            exit={{ y: 24, scale: 0.97, opacity: 0 }}
            transition={{ type: 'spring', stiffness: 360, damping: 30 }}
            onClick={(e) => e.stopPropagation()}
          >
            {/* Header */}
            <div className="flex items-center gap-4 px-6 pt-6 pb-4">
              {cover ? (
                <img src={cover} alt="" className="h-16 w-12 rounded-lg object-cover shadow-lg" />
              ) : (
                <div className="h-16 w-12 rounded-lg bg-zinc-800" />
              )}
              <div className="flex-1 min-w-0">
                <p className="text-[11px] uppercase tracking-wider text-zinc-500">Play</p>
                <h2 className="text-lg font-semibold text-zinc-50 truncate">{game?.title ?? 'Game'}</h2>
                <p className="text-sm text-zinc-400">What are you playing with?</p>
              </div>
              <button
                type="button"
                onClick={() => close(null)}
                className="self-start rounded-lg p-1.5 text-zinc-500 hover:bg-white/10 hover:text-zinc-100"
                aria-label="Cancel"
              >
                <X size={18} />
              </button>
            </div>

            {/* Choices */}
            <div className="grid grid-cols-4 gap-2.5 px-6">
              {CHOICES.map((d, i) => {
                const st = statusFor(d, pads, hh);
                const active = choice === d;
                return (
                  <button
                    key={d}
                    type="button"
                    onClick={() => setChoice(d)}
                    onDoubleClick={() => {
                      setChoice(d);
                      play();
                    }}
                    className={`relative flex flex-col items-center gap-2 rounded-2xl border px-2 pt-4 pb-3 text-center transition-all outline-none ${
                      active
                        ? 'border-violet-400 bg-violet-500/15 shadow-[0_0_0_3px_rgba(139,92,246,0.25)]'
                        : 'border-white/10 bg-zinc-900/60 hover:border-white/25 hover:bg-zinc-900'
                    }`}
                  >
                    <span className="absolute left-2 top-1.5 text-[10px] font-mono text-zinc-600">{i + 1}</span>
                    <span className={active ? 'text-violet-200' : 'text-zinc-300'}>
                      <DeviceGlyph device={d} size={34} />
                    </span>
                    <span className="text-[13px] font-medium leading-tight text-zinc-100">
                      {d === 'auto' ? 'Auto-detect' : INPUT_DEVICE_LABEL[d]}
                    </span>
                    <span className={`flex items-center gap-1.5 text-[10.5px] leading-tight ${TONE[st.tone]}`}>
                      <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${DOT[st.tone]}`} />
                      {st.text}
                    </span>
                  </button>
                );
              })}
            </div>

            {/* What will happen */}
            <div className="mx-6 mt-4 rounded-2xl border border-white/10 bg-black/30 px-4 py-3 min-h-[92px]">
              <div className="flex items-center gap-2">
                <p className="text-[10px] uppercase tracking-wider text-zinc-500">What XandStation sets up</p>
                {planLoading && <Loader2 size={11} className="animate-spin text-zinc-500" />}
              </div>
              {plan ? (
                <>
                  <p className="mt-1 text-sm font-medium text-zinc-100">{plan.title}</p>
                  <p className="mt-0.5 text-xs text-zinc-400">{plan.detail}</p>
                  {plan.warnings.map((w, i) => (
                    <p key={i} className="mt-1.5 flex items-start gap-1.5 text-xs text-amber-300">
                      <AlertTriangle size={13} className="mt-0.5 shrink-0" />
                      <span>{w}</span>
                    </p>
                  ))}
                </>
              ) : (
                <p className="mt-1 text-xs text-zinc-500">…</p>
              )}

              {override && (
                <div className="mt-2.5 flex items-center gap-2 rounded-lg bg-violet-500/10 px-3 py-2 text-xs text-violet-200">
                  <Info size={13} className="shrink-0" />
                  <span className="flex-1">
                    This game has its own controller setting: <b>{OVERRIDE_LABEL[override] ?? override}</b>.
                  </span>
                  <button
                    type="button"
                    onClick={useMyChoice}
                    className="shrink-0 rounded-md bg-violet-500/25 px-2 py-1 font-medium hover:bg-violet-500/40"
                  >
                    Use my choice instead
                  </button>
                </div>
              )}

              {showHidHideFix && (
                <div className="mt-2.5 flex items-center gap-2 rounded-lg bg-amber-500/10 px-3 py-2 text-xs text-amber-200">
                  <ShieldAlert size={13} className="shrink-0" />
                  <span className="flex-1">HidHide is hiding a controller from XandStation.</span>
                  <button
                    type="button"
                    onClick={fixHidHide}
                    disabled={fixing}
                    className="shrink-0 rounded-md bg-amber-500/25 px-2 py-1 font-medium hover:bg-amber-500/40 disabled:opacity-50"
                  >
                    {fixing ? 'Asking Windows…' : 'Allow XandStation'}
                  </button>
                </div>
              )}
              {fixError && <p className="mt-1.5 text-xs text-red-400">{fixError}</p>}
            </div>

            {/* Footer */}
            <div className="flex items-center gap-3 px-6 py-4">
              <label className="flex items-center gap-2 text-xs text-zinc-400 cursor-pointer select-none">
                <input
                  type="checkbox"
                  className="accent-violet-500"
                  checked={dontAsk}
                  onChange={(e) => setDontAsk(e.target.checked)}
                />
                Don&apos;t ask again
                <span className="text-zinc-600">(turn back on in Settings → Controllers)</span>
              </label>
              <div className="flex-1" />
              <button
                type="button"
                onClick={() => close(null)}
                className="rounded-xl px-4 py-2 text-sm text-zinc-300 hover:bg-white/10"
              >
                Cancel <span className="ml-1 text-[10px] text-zinc-500">Esc</span>
              </button>
              <button
                type="button"
                onClick={play}
                disabled={starting}
                autoFocus
                className="flex items-center gap-2 rounded-xl bg-violet-600 px-5 py-2 text-sm font-semibold text-white shadow-lg hover:bg-violet-500 disabled:opacity-60"
              >
                {starting ? <Loader2 size={16} className="animate-spin" /> : <Play size={16} fill="currentColor" />}
                Play
                <span className="ml-1 text-[10px] font-normal text-violet-200/70">Enter</span>
              </button>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

import { useEffect, useMemo, useState } from 'react';
import { Square } from 'lucide-react';
import type { Game } from '../../types';
import { gameBackgroundUrl } from '../../utils/gameImages';
import type { ControllerKind } from '../../hooks/useController';

interface NowPlayingScreenProps {
  game: Game;
  /** Called when the user wants to open the stop/minimize dialog. */
  onShowDialog: () => void;
  /** Whether a stop request is currently in flight. */
  stopping?: boolean;
  /** Controller kind for the on-screen prompt glyph (gamepad / keyboard). */
  kind: ControllerKind;
}

/**
 * Full-screen "Now Playing" overlay shown while a game is running.
 *
 * Mirrors the PS5 launch screen: full-bleed wallpaper of the game,
 * cinematic gradient overlay, the title centered, and a single big
 * "Stop game" call-to-action. Both controller and keyboard open a
 * confirmation dialog — the game is never killed directly from here.
 */
export function NowPlayingScreen({ game, onShowDialog, stopping, kind }: NowPlayingScreenProps) {
  const wallpaper = useMemo(() => gameBackgroundUrl(game), [game]);
  const [elapsed, setElapsed] = useState(0);

  useEffect(() => {
    setElapsed(0);
    const id = window.setInterval(() => setElapsed((s) => s + 1), 1000);
    return () => window.clearInterval(id);
  }, [game.id]);

  // No gamepad/keyboard bindings here — the only way to open the
  // stop dialog is the global hotkey (Select+Start / Ctrl+F12) handled
  // by the backend, or clicking the on-screen Stop button.

  return (
    <div className="fixed inset-0 z-[60] bg-black flex items-center justify-center overflow-hidden">
      {/* ---------- Full-bleed wallpaper ---------- */}
      {wallpaper ? (
        <img
          src={wallpaper}
          alt=""
          aria-hidden
          className="absolute inset-0 w-full h-full object-cover scale-[1.05]"
          draggable={false}
        />
      ) : (
        <div className="absolute inset-0 bg-gradient-to-br from-violet-900/40 via-zinc-900 to-black" />
      )}

      {/* Vignette + bottom darkening so the centered text always reads */}
      <div className="absolute inset-0 bg-black/55" />
      <div className="absolute inset-0 bg-gradient-to-t from-black via-black/40 to-transparent" />
      <div className="absolute inset-0 bg-[radial-gradient(circle_at_center,transparent_0%,rgba(0,0,0,0.55)_100%)]" />

      {/* ---------- Content ---------- */}
      <div className="relative z-10 flex flex-col items-center text-center px-12 max-w-5xl">
        <span className="text-[11px] font-bold tracking-[0.5em] text-white/70 uppercase mb-6">
          Now Playing
        </span>
        <h1 className="font-display-sans text-white text-6xl xl:text-7xl font-extrabold tracking-tight leading-tight drop-shadow-[0_8px_30px_rgba(0,0,0,0.8)]">
          {game.title}
        </h1>

        {(game.developers.length > 0 || game.release_year) && (
          <p className="mt-4 text-base text-zinc-300/90">
            {game.developers.join(', ')}
            {game.developers.length > 0 && game.release_year ? ' · ' : ''}
            {game.release_year ?? ''}
          </p>
        )}

        {/* Live session timer */}
        <div className="mt-8 flex items-center gap-3 text-zinc-200">
          <span className="w-2 h-2 rounded-full bg-emerald-400 animate-pulse shadow-[0_0_12px_rgba(52,211,153,0.8)]" />
          <span className="font-mono tabular-nums text-lg tracking-wider">
            {formatHHMMSS(elapsed)}
          </span>
        </div>

        {/* ---------- Stop button ---------- */}
        <button
          type="button"
          onClick={onShowDialog}
          disabled={stopping}
          className={[
            'mt-12 inline-flex items-center gap-3 px-10 py-4 rounded-2xl text-base font-bold',
            'bg-red-600/90 hover:bg-red-500 text-white shadow-[0_18px_50px_rgba(220,38,38,0.55)]',
            'border border-red-400/30 transition-all hover:scale-[1.02] active:scale-[0.98]',
            'disabled:opacity-60 disabled:cursor-not-allowed',
          ].join(' ')}
        >
          <Square size={20} fill="currentColor" />
          {stopping ? 'Stopping…' : 'Stop game'}
        </button>

        <p className="mt-5 text-xs text-zinc-400/80">
          {kind === 'keyboard' ? (
            <>
              Press <Kbd>Ctrl</Kbd> + <Kbd>F12</Kbd> to stop or minimize the game.
            </>
          ) : (
            <>Hold Select + Start to stop or minimize the game.</>
          )}
        </p>
      </div>
    </div>
  );
}

function Kbd({ children }: { children: React.ReactNode }) {
  return (
    <span className="inline-flex items-center px-2 py-0.5 mx-1 rounded-md bg-white/10 border border-white/20 text-[11px] font-semibold text-white/90 tracking-wide align-middle">
      {children}
    </span>
  );
}

function formatHHMMSS(totalSeconds: number): string {
  const h = Math.floor(totalSeconds / 3600);
  const m = Math.floor((totalSeconds % 3600) / 60);
  const s = totalSeconds % 60;
  const pad = (n: number) => String(n).padStart(2, '0');
  return h > 0 ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

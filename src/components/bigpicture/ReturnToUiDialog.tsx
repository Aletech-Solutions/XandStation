import { useCallback, useEffect, useRef } from 'react';
import { Square, Minimize2, X } from 'lucide-react';
import { useController, type ControllerKind } from '../../hooks/useController';

interface ReturnToUiDialogProps {
  gameName: string;
  kind: ControllerKind;
  onClose: () => void;
  onMinimize: () => void;
  onCancel: () => void;
}

/**
 * Full-screen overlay dialog shown when the user presses the global
 * "return to UI" hotkey (Ctrl+F12 / Select+Start). Offers three
 * choices: close the game, minimize it, or go back.
 */
export function ReturnToUiDialog({
  gameName,
  kind,
  onClose,
  onMinimize,
  onCancel,
}: ReturnToUiDialogProps) {
  const focusRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    focusRef.current?.focus();
  }, []);

  const handleAction = useCallback(
    (action: string) => {
      if (action === 'back') onCancel();
      if (action === 'confirm') onMinimize();
    },
    [onCancel, onMinimize]
  );
  useController({ onAction: handleAction });

  useEffect(() => {
    const handleKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        onCancel();
      }
    };
    window.addEventListener('keydown', handleKey);
    return () => window.removeEventListener('keydown', handleKey);
  }, [onCancel]);

  return (
    <div className="fixed inset-0 z-[80] flex items-center justify-center">
      {/* Backdrop */}
      <div
        className="absolute inset-0 bg-black/70 backdrop-blur-sm"
        onClick={onCancel}
      />

      {/* Card */}
      <div className="relative z-10 w-full max-w-md rounded-3xl bg-zinc-900/95 border border-zinc-700/50 shadow-[0_40px_100px_rgba(0,0,0,0.8)] p-8 text-center">
        <p className="text-[10px] font-bold tracking-[0.4em] text-zinc-400 uppercase mb-3">
          Game Running
        </p>
        <h2 className="text-2xl font-bold text-white mb-1 leading-snug">
          {gameName}
        </h2>
        <p className="text-sm text-zinc-400 mb-8">
          What would you like to do?
        </p>

        <div className="flex flex-col gap-3">
          <button
            type="button"
            onClick={onClose}
            className={[
              'flex items-center justify-center gap-3 w-full px-6 py-4 rounded-2xl text-base font-bold',
              'bg-red-600/90 hover:bg-red-500 text-white',
              'border border-red-400/30 transition-all hover:scale-[1.01] active:scale-[0.99]',
              'shadow-[0_8px_30px_rgba(220,38,38,0.4)]',
            ].join(' ')}
          >
            <Square size={18} fill="currentColor" />
            Close Game
          </button>

          <button
            ref={focusRef}
            type="button"
            onClick={onMinimize}
            className={[
              'flex items-center justify-center gap-3 w-full px-6 py-4 rounded-2xl text-base font-bold',
              'bg-blue-600/90 hover:bg-blue-500 text-white',
              'border border-blue-400/30 transition-all hover:scale-[1.01] active:scale-[0.99]',
              'shadow-[0_8px_30px_rgba(37,99,235,0.3)]',
            ].join(' ')}
          >
            <Minimize2 size={18} />
            Minimize Game
          </button>

          <button
            type="button"
            onClick={onCancel}
            className={[
              'flex items-center justify-center gap-3 w-full px-6 py-4 rounded-2xl text-base font-bold',
              'bg-zinc-700/60 hover:bg-zinc-600/80 text-zinc-200',
              'border border-zinc-600/30 transition-all hover:scale-[1.01] active:scale-[0.99]',
            ].join(' ')}
          >
            <X size={18} />
            Cancel
          </button>
        </div>

        <p className="mt-6 text-[11px] text-zinc-500">
          {kind === 'keyboard' ? (
            <>
              <Kbd>Ctrl</Kbd> + <Kbd>F12</Kbd> to open this dialog
            </>
          ) : (
            <>Select + Start to open this dialog</>
          )}
        </p>
      </div>
    </div>
  );
}

function Kbd({ children }: { children: React.ReactNode }) {
  return (
    <span className="inline-flex items-center px-1.5 py-0.5 mx-0.5 rounded-md bg-white/10 border border-white/20 text-[10px] font-semibold text-white/80 tracking-wide align-middle">
      {children}
    </span>
  );
}

import { useEffect, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { Gamepad2, Unplug } from 'lucide-react';

interface ToastEntry {
  id: number;
  message: string;
  connected: boolean;
}

let nextId = 0;

/**
 * PS5-style toast that slides in from the bottom-right when a
 * controller is connected or disconnected. Auto-dismisses after 3 s.
 */
export function ControllerToast() {
  const [toasts, setToasts] = useState<ToastEntry[]>([]);

  useEffect(() => {
    const onConnect = (e: GamepadEvent) => {
      const name = friendlyName(e.gamepad.id);
      const entry: ToastEntry = { id: nextId++, message: `${name} connected`, connected: true };
      setToasts((prev) => [...prev, entry]);
      setTimeout(() => setToasts((prev) => prev.filter((t) => t.id !== entry.id)), 3000);
    };

    const onDisconnect = () => {
      const entry: ToastEntry = { id: nextId++, message: 'Controller disconnected', connected: false };
      setToasts((prev) => [...prev, entry]);
      setTimeout(() => setToasts((prev) => prev.filter((t) => t.id !== entry.id)), 3000);
    };

    window.addEventListener('gamepadconnected', onConnect);
    window.addEventListener('gamepaddisconnected', onDisconnect);
    return () => {
      window.removeEventListener('gamepadconnected', onConnect);
      window.removeEventListener('gamepaddisconnected', onDisconnect);
    };
  }, []);

  return (
    <div className="fixed bottom-8 right-8 z-[9998] flex flex-col items-end gap-2 pointer-events-none">
      <AnimatePresence>
        {toasts.map((t) => (
          <motion.div
            key={t.id}
            initial={{ opacity: 0, x: 80, scale: 0.9 }}
            animate={{ opacity: 1, x: 0, scale: 1 }}
            exit={{ opacity: 0, x: 80, scale: 0.9 }}
            transition={{ type: 'spring', stiffness: 400, damping: 30 }}
            className="flex items-center gap-3 bg-zinc-900/90 backdrop-blur-lg border border-white/10 rounded-2xl px-5 py-3 shadow-2xl"
          >
            {t.connected ? (
              <Gamepad2 size={18} className="text-emerald-400 shrink-0" />
            ) : (
              <Unplug size={18} className="text-zinc-400 shrink-0" />
            )}
            <span className="text-sm font-medium text-zinc-100 whitespace-nowrap">{t.message}</span>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}

function friendlyName(rawId: string): string {
  const s = rawId.toLowerCase();
  if (s.includes('dualsense')) return 'DualSense';
  if (s.includes('dualshock') || s.includes('054c')) return 'PlayStation';
  if (s.includes('xbox') || s.includes('xinput') || s.includes('045e')) return 'Xbox';
  return 'Controller';
}

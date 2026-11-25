import { useEffect, useState } from 'react';
import { api } from '../api';

const POLL_MS = 5000;

export interface Ds4WindowsStatus {
  /** Whether a DS4Windows.exe path has been set in Settings at all — the
   *  indicator should stay hidden entirely for users who don't use it. */
  configured: boolean;
  /** Whether DS4Windows.exe is currently running. */
  running: boolean;
}

const INITIAL: Ds4WindowsStatus = { configured: false, running: false };

/**
 * Live DS4Windows on/off status for the Big Picture homepage header, so
 * "Controller Emulation ON/OFF" always reflects reality — including when it
 * was started/stopped from the Settings toggle, a game's per-game override,
 * or closed externally. Polling is skipped entirely once we know no path is
 * configured, so users who don't use DS4Windows pay no cost.
 */
export function useDs4WindowsStatus(enabled: boolean): Ds4WindowsStatus {
  const [status, setStatus] = useState<Ds4WindowsStatus>(INITIAL);

  useEffect(() => {
    if (!enabled) return;
    let cancelled = false;

    const poll = async () => {
      try {
        const settings = await api.controllers.getSettings();
        const configured = Boolean(settings.ds4windows_path);
        if (cancelled) return;
        if (!configured) {
          setStatus({ configured: false, running: false });
          return;
        }
        const running = await api.controllers.ds4WindowsRunning();
        if (cancelled) return;
        setStatus({ configured: true, running });
      } catch {
        // Best-effort status indicator — never throw into the homepage.
      }
    };

    poll();
    const id = window.setInterval(poll, POLL_MS);
    return () => {
      cancelled = true;
      window.clearInterval(id);
    };
  }, [enabled]);

  return status;
}

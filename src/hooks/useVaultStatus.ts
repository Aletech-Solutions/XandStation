import { useEffect, useState } from 'react';
import { api } from '../api';

const POLL_MS = 10000;

export interface VaultStatus {
  /** Whether a vault node has been configured at all — the indicator stays
   *  hidden entirely for users who don't use cold storage. */
  configured: boolean;
  /** Whether the configured vault node answered its last status probe. */
  online: boolean;
}

const INITIAL: VaultStatus = { configured: false, online: false };

/**
 * Live vault reachability for the Big Picture homepage header, so a
 * "Vault Online/Offline" badge always reflects reality — the node process can
 * be started, stopped, or crash independently of the app. Polling is skipped
 * entirely until a vault is actually configured, so users who don't use cold
 * storage pay no cost and see no badge.
 */
export function useVaultStatus(enabled: boolean): VaultStatus {
  const [status, setStatus] = useState<VaultStatus>(INITIAL);

  useEffect(() => {
    if (!enabled) return;
    let cancelled = false;

    const poll = async () => {
      try {
        const cfg = await api.vault.getConfig();
        if (cancelled) return;
        if (!cfg.configured) {
          setStatus({ configured: false, online: false });
          return;
        }
        try {
          await api.vault.status();
          if (cancelled) return;
          setStatus({ configured: true, online: true });
        } catch {
          if (cancelled) return;
          setStatus({ configured: true, online: false });
        }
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

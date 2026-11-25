import { api } from '../api';
import { useLibraryStore } from '../store';

/**
 * Fully quit XandStation (kill the running instance), not just close a menu or
 * drop back to desktop mode. Stops any running game first so we don't orphan a
 * child process, then asks the backend to exit.
 *
 * The exit is deliberately done in Rust rather than via `Window.close()` from
 * JS: window closing is gated behind a capability the app doesn't grant, so the
 * JS call is rejected and the app simply keeps running. Going through the
 * backend also guarantees the app's `RunEvent::Exit` teardown runs.
 */
export async function quitApp(): Promise<void> {
  const { runningGameId, stopGame } = useLibraryStore.getState();
  if (runningGameId) {
    try {
      await stopGame(runningGameId);
    } catch {
      /* best-effort: the OS may have already reaped it */
    }
  }
  // Not swallowed: if the app can't exit the user needs to know why, otherwise
  // the button looks dead — exactly the failure this replaced.
  await api.app.quit();
}

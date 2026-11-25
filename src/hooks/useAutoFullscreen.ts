import { useEffect } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';

interface UseAutoFullscreenOptions {
  /**
   * Master switch — when `false` the hook is a no-op. Lets callers wire
   * up a "windowed mode" toggle without conditionally calling the hook
   * (which would violate React's rules of hooks).
   *
   * Default: `true`.
   */
  enabled?: boolean;

  /**
   * Whether to hide the window's title bar / chrome alongside entering
   * fullscreen. The console-style Big Picture experience wants this on,
   * but a future "kiosk-fullscreen but keep decorations" caller can flip
   * it off.
   *
   * Default: `true`.
   */
  hideDecorations?: boolean;

  /**
   * Whether the original windowed-with-decorations state should be
   * restored when the component using this hook unmounts. Useful so
   * unmounting Big Picture (e.g. when switching to desktop mode) doesn't
   * leave the user trapped in a borderless fullscreen window.
   *
   * Default: `true`.
   */
  restoreOnUnmount?: boolean;
}

/**
 * Drive the Tauri window into fullscreen (and optionally hide its
 * decorations) for as long as the calling component is mounted.
 *
 * This is the same behaviour Big Picture mode used to inline; pulling it
 * into a hook lets any page request the same console-style presentation
 * with one line, and means we have a single place to fix Tauri permission
 * or platform-specific quirks.
 *
 * The hook performs its window calls inside `useEffect`, so it's safe to
 * call during normal render (it won't fire during SSR / Vitest where
 * `getCurrentWindow()` would fail). Errors from Tauri are logged but
 * never thrown — fullscreen is a polish, not a correctness requirement.
 *
 * @example
 * // Always-on fullscreen for a Big Picture page:
 * useAutoFullscreen();
 *
 * @example
 * // Toggle fullscreen with a "windowed mode" state:
 * const [windowed, setWindowed] = useState(false);
 * useAutoFullscreen({ enabled: !windowed });
 */
export function useAutoFullscreen({
  enabled = true,
  hideDecorations = true,
  restoreOnUnmount = true,
}: UseAutoFullscreenOptions = {}): void {
  useEffect(() => {
    const win = getCurrentWindow();

    if (!enabled) {
      // Pop the user back to a normal windowed state when the caller
      // explicitly disables fullscreen mid-session.
      win.setFullscreen(false).catch(console.error);
      win.setDecorations(true).catch(console.error);
      return;
    }

    win.setDecorations(!hideDecorations).catch(console.error);
    win.setFullscreen(true).catch(console.error);

    if (!restoreOnUnmount) return;

    return () => {
      // Always leave fullscreen + restore decorations on unmount so the
      // user isn't left in a chromeless borderless window if they
      // navigate away (e.g. exiting Big Picture to desktop mode).
      win.setFullscreen(false).catch(console.error);
      win.setDecorations(true).catch(console.error);
    };
  }, [enabled, hideDecorations, restoreOnUnmount]);
}

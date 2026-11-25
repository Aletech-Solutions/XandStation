import { useEffect, useRef, useState } from 'react';
import { assetUrl } from '../utils/assetUrl';

const CYCLE_MS = 3000;
const DWELL_MS = 5000;

export interface FocusedScreenshotsState {
  /** Current screenshot URL ready for `<img src>`. Null while dwelling or no screenshots. */
  url: string | null;
  /** Next screenshot URL for crossfade. */
  nextUrl: string | null;
  /** True when showing `nextUrl` (caller should fade to it). */
  showNext: boolean;
  /** True once the first screenshot has been resolved and is ready to display. */
  ready: boolean;
}

const INITIAL: FocusedScreenshotsState = {
  url: null,
  nextUrl: null,
  showNext: false,
  ready: false,
};

/**
 * Hook: after a dwell period, cycle through a game's screenshots with
 * crossfade timing. Returns two URLs so the caller can stack two `<img>`
 * elements and toggle opacity between them.
 */
export function useFocusedScreenshots(
  screenshots: string[] | undefined,
  enabled: boolean,
): FocusedScreenshotsState {
  const [state, setState] = useState<FocusedScreenshotsState>(INITIAL);
  const idxRef = useRef(0);
  const intervalRef = useRef<number | undefined>(undefined);

  useEffect(() => {
    setState(INITIAL);
    idxRef.current = 0;
    if (intervalRef.current !== undefined) {
      clearInterval(intervalRef.current);
      intervalRef.current = undefined;
    }

    if (!enabled || !screenshots || screenshots.length === 0) return;

    const urls = screenshots
      .map((p) => assetUrl(p))
      .filter((u): u is string => u != null);

    if (urls.length === 0) return;

    let cancelled = false;

    const dwellTimer = window.setTimeout(() => {
      if (cancelled) return;

      setState({
        url: urls[0],
        nextUrl: urls.length > 1 ? urls[1] : null,
        showNext: false,
        ready: true,
      });
      idxRef.current = 0;

      if (urls.length <= 1) return;

      intervalRef.current = window.setInterval(() => {
        if (cancelled) return;

        setState((prev) => {
          const nextIdx = (idxRef.current + 1) % urls.length;
          idxRef.current = nextIdx;
          const upcomingIdx = (nextIdx + 1) % urls.length;

          if (prev.showNext) {
            return {
              url: urls[upcomingIdx],
              nextUrl: prev.nextUrl,
              showNext: false,
              ready: true,
            };
          } else {
            return {
              url: prev.url,
              nextUrl: urls[nextIdx],
              showNext: true,
              ready: true,
            };
          }
        });
      }, CYCLE_MS);
    }, DWELL_MS);

    return () => {
      cancelled = true;
      window.clearTimeout(dwellTimer);
      if (intervalRef.current !== undefined) {
        clearInterval(intervalRef.current);
        intervalRef.current = undefined;
      }
    };
  }, [screenshots, enabled]);

  return state;
}

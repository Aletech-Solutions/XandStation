import { useCallback, useEffect, useRef } from 'react';

/**
 * Path to the ambient menu loop. Lives in `public/sound/` so Vite serves
 * it verbatim and Tauri's bundler picks it up automatically.
 */
const BUBBLE_MENU_URL = '/sound/bubble-menu.mp3';
/** Short slide SFX played on tile/tab navigation. */
const SLIDE_URL = '/sound/slide.mp3';

/**
 * Ambient track volume. Kept very low because the user explicitly asked
 * for music that doesn't compete with the UI. Loud enough to feel
 * present, quiet enough to ignore.
 */
const BUBBLE_MENU_VOLUME = 0.08;
/**
 * Slide SFX volume — louder than the bed so the navigational tick is
 * crisp without overwhelming.
 */
const SLIDE_VOLUME = 0.45;
/** Minimum gap between slide SFX retriggers (ms). Prevents the sound
 *  from machine-gunning when the user mashes the dpad. */
const SLIDE_THROTTLE_MS = 60;

interface BigPictureAudio {
  /** Trigger the slide effect (e.g. on tile/tab navigation). */
  playSlide: () => void;
}

/**
 * Manages the Big Picture mode soundscape:
 *   * a quiet looping background track ("Bubble Menu") that runs while
 *     the page is mounted and pauses when it unmounts;
 *   * a `playSlide()` callback that plays the slide SFX from a small
 *     pool so successive presses don't cut each other off.
 *
 * Autoplay: the loop is started best-effort. If a future webview blocks
 * autoplay we re-attempt on the first user interaction so the music kicks
 * in as soon as the user touches anything.
 */
export function useBigPictureAudio(enabled: boolean = true): BigPictureAudio {
  // Hold the looping ambient instance in a ref so it survives renders
  // without being recreated.
  const ambientRef = useRef<HTMLAudioElement | null>(null);
  // Pre-allocate a small pool of slide-SFX instances so we can play the
  // same effect concurrently (e.g. user holds left arrow → tile jumps
  // multiple times with overlapping ticks).
  const slidePoolRef = useRef<HTMLAudioElement[]>([]);
  const slideIdxRef = useRef<number>(0);
  const lastSlideAtRef = useRef<number>(0);

  // ---------- Ambient background loop ----------
  useEffect(() => {
    if (!enabled) return;

    const audio = new Audio(BUBBLE_MENU_URL);
    audio.loop = true;
    audio.volume = BUBBLE_MENU_VOLUME;
    audio.preload = 'auto';
    ambientRef.current = audio;

    let unlockHandler: (() => void) | undefined;

    const tryPlay = () => {
      const p = audio.play();
      if (p && typeof p.catch === 'function') {
        p.catch(() => {
          // Autoplay blocked. Retry on the first user gesture so the
          // music still comes in when the user interacts with the page.
          unlockHandler = () => {
            audio.play().catch(() => {
              // Give up silently — the rest of Big Picture works fine
              // without ambient music.
            });
            window.removeEventListener('keydown', unlockHandler!);
            window.removeEventListener('mousedown', unlockHandler!);
            window.removeEventListener('pointerdown', unlockHandler!);
          };
          window.addEventListener('keydown', unlockHandler, { once: true });
          window.addEventListener('mousedown', unlockHandler, { once: true });
          window.addEventListener('pointerdown', unlockHandler, { once: true });
        });
      }
    };
    tryPlay();

    return () => {
      try {
        audio.pause();
        audio.currentTime = 0;
        audio.src = '';
      } catch {
        // Some webviews throw if the element is already torn down.
      }
      ambientRef.current = null;
      if (unlockHandler) {
        window.removeEventListener('keydown', unlockHandler);
        window.removeEventListener('mousedown', unlockHandler);
        window.removeEventListener('pointerdown', unlockHandler);
      }
    };
  }, [enabled]);

  // ---------- Slide SFX pool ----------
  useEffect(() => {
    if (!enabled) return;
    // Three concurrent voices is plenty for navigational SFX even when
    // axis repeats are firing back-to-back.
    const pool: HTMLAudioElement[] = [];
    for (let i = 0; i < 3; i += 1) {
      const a = new Audio(SLIDE_URL);
      a.volume = SLIDE_VOLUME;
      a.preload = 'auto';
      pool.push(a);
    }
    slidePoolRef.current = pool;
    slideIdxRef.current = 0;

    return () => {
      for (const a of pool) {
        try {
          a.pause();
          a.src = '';
        } catch {
          // ignore teardown errors
        }
      }
      slidePoolRef.current = [];
    };
  }, [enabled]);

  const playSlide = useCallback(() => {
    if (!enabled) return;
    const now = Date.now();
    if (now - lastSlideAtRef.current < SLIDE_THROTTLE_MS) return;
    lastSlideAtRef.current = now;

    const pool = slidePoolRef.current;
    if (pool.length === 0) return;
    const audio = pool[slideIdxRef.current];
    slideIdxRef.current = (slideIdxRef.current + 1) % pool.length;
    try {
      audio.currentTime = 0;
      const p = audio.play();
      if (p && typeof p.catch === 'function') {
        p.catch(() => {
          // Autoplay-blocked or interrupted; safe to ignore — SFX is
          // non-essential.
        });
      }
    } catch {
      // ignore — non-essential audio
    }
  }, [enabled]);

  return { playSlide };
}

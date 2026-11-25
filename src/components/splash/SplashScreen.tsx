import { useEffect, useRef, useState } from 'react';
import { DEFAULT_THEME } from '../../api';
import { loadTheme } from '../../hooks/useTheme';
import type { ThemeConfig } from '../../types';

interface SplashScreenProps {
  /** Total duration before auto-dismiss (ms). Includes the fade-out tail. */
  duration?: number;
  /** Notified once the splash has finished its fade-out and is unmounted. */
  onFinished: () => void;
  /**
   * Whether the user can dismiss the splash early via keyboard / mouse /
   * gamepad input. Defaults to `true` (the cold-start splash). Pass
   * `false` for the launch-game splash so an accidental button press
   * doesn't expose the briefly-windowed game flash mid-load.
   */
  skippable?: boolean;
  /** Main wordmark text. Defaults to the theme's splashTitle. */
  title?: string;
  /** Subtitle shown below the wordmark. Defaults to the theme's splashSubtitle. */
  subtitle?: string;
}

const FADE_DURATION = 600;
/** Logo sting played as the wordmark animates in. Lives in `public/sound/`
 *  so Vite serves it at this path verbatim in dev and bundles it into the
 *  Tauri build automatically. */
const LOGO_POP_URL = '/sound/logo-pop.mp3';
/** Default playback volume for the brand sting. Loud enough to feel
 *  cinematic without startling users on headphones. */
const LOGO_POP_VOLUME = 0.7;

/**
 * Cold-start brand pre-roll. Renders a fullscreen black canvas with the
 * `XANDSTATION` wordmark animating in letter-by-letter, followed by a
 * golden italic "Royal" subtitle with a slow shimmer pass. Dismisses on
 * click, key, or controller button so impatient users can skip it.
 *
 * Uses Noto Sans + Noto Serif (bundled locally via @fontsource) so it
 * renders correctly even on a fully offline first-launch.
 */
export function SplashScreen({
  duration = 3600,
  onFinished,
  skippable = true,
  title,
  subtitle,
}: SplashScreenProps) {
  // `leaving` triggers the CSS fade-out; the parent unmounts us once
  // `finished` flips to true so we don't keep occupying the DOM.
  const [leaving, setLeaving] = useState(false);

  // Hold a single `Audio` instance for the whole splash lifetime so we
  // can stop it cleanly on skip / unmount and avoid the sting bleeding
  // into the library when the user dismisses early.
  const audioRef = useRef<HTMLAudioElement | null>(null);

  // Kick off the brand sting on mount. Tauri's webview generally allows
  // autoplay for app-bundled assets, but we still wrap it in a try/catch
  // so a future autoplay-blocked browser preview doesn't throw during
  // hot-reload.
  useEffect(() => {
    const audio = new Audio(LOGO_POP_URL);
    audio.volume = LOGO_POP_VOLUME;
    audio.preload = 'auto';
    audioRef.current = audio;

    const playPromise = audio.play();
    if (playPromise && typeof playPromise.catch === 'function') {
      playPromise.catch((err) => {
        // Most likely autoplay was blocked. Not fatal — the splash is
        // still visually correct.
        console.warn('[splash] failed to play logo sting:', err);
      });
    }

    return () => {
      // Pause + release so we don't keep the audio resource around.
      try {
        audio.pause();
        audio.currentTime = 0;
        audio.src = '';
      } catch {
        // Some webviews throw if the element is already torn down; safe to
        // ignore.
      }
      audioRef.current = null;
    };
  }, []);

  useEffect(() => {
    const t = setTimeout(() => setLeaving(true), Math.max(0, duration - FADE_DURATION));
    return () => clearTimeout(t);
  }, [duration]);

  // After the fade-out completes, notify the parent.
  useEffect(() => {
    if (!leaving) return;
    const t = setTimeout(onFinished, FADE_DURATION);
    return () => clearTimeout(t);
  }, [leaving, onFinished]);

  // Allow the user to skip the intro with any input — keyboard, mouse,
  // or gamepad. Keeps the experience snappy on subsequent launches.
  // Disabled when `skippable` is false (e.g. the launch-game splash, where
  // an early dismiss would expose the briefly-windowed game underneath).
  useEffect(() => {
    if (!skippable) return;
    const skip = () => {
      // Fade the audio out alongside the visual fade so the cut isn't
      // jarring when the user mashes a key.
      const a = audioRef.current;
      if (a) {
        const fade = setInterval(() => {
          if (a.volume <= 0.05) {
            a.pause();
            clearInterval(fade);
          } else {
            a.volume = Math.max(0, a.volume - 0.1);
          }
        }, FADE_DURATION / 12);
      }
      setLeaving(true);
    };
    window.addEventListener('keydown', skip, { once: true });
    window.addEventListener('mousedown', skip, { once: true });
    // Gamepad: poll every 100ms to detect any button press. We can't
    // attach an event listener to gamepad buttons in the standard API.
    let gamepadInterval: number | undefined;
    if ('getGamepads' in navigator) {
      gamepadInterval = window.setInterval(() => {
        const pads = navigator.getGamepads();
        for (const p of pads) {
          if (p?.buttons?.some((b) => b.pressed)) {
            skip();
            break;
          }
        }
      }, 100);
    }
    return () => {
      window.removeEventListener('keydown', skip);
      window.removeEventListener('mousedown', skip);
      if (gamepadInterval !== undefined) clearInterval(gamepadInterval);
    };
  }, [skippable]);

  // Load theme for customizable splash text
  const [theme, setTheme] = useState<ThemeConfig>(DEFAULT_THEME);
  useEffect(() => {
    loadTheme().then(setTheme).catch(() => {});
  }, []);

  const resolvedTitle = title ?? theme.splashTitle;
  const resolvedSubtitle = subtitle ?? theme.splashSubtitle;

  // Per-letter stagger — 75ms between letters keeps the reveal punchy
  // without making the user wait too long for the subtitle to land.
  const letters = resolvedTitle.split('');

  return (
    <div
      className={[
        'fixed inset-0 z-[100] flex flex-col items-center justify-center select-none',
        // The black backdrop is opaque on the first paint — no fade-in
        // here, otherwise the library briefly shows through. Only the
        // inner glow and the title content animate.
        'bg-black overflow-hidden',
        leaving ? 'splash-leaving' : '',
      ].join(' ')}
      aria-hidden
    >
      {/* Ambient backdrop — a faint radial bloom that pulses behind the
          title, plus a deep vignette so the centre reads cleanly. */}
      <div
        className="splash-glow absolute inset-0 pointer-events-none"
        style={{
          background:
            'radial-gradient(ellipse at center, rgba(214, 152, 28, 0.18) 0%, rgba(60, 30, 0, 0.08) 35%, rgba(0,0,0,0) 70%)',
        }}
      />
      <div
        className="absolute inset-0 pointer-events-none"
        style={{
          background:
            'radial-gradient(ellipse at center, rgba(0,0,0,0) 40%, rgba(0,0,0,0.85) 100%)',
        }}
      />

      {/* ---------- Wordmark ---------- */}
      <h1
        className="font-display-sans relative text-white text-[clamp(2.4rem,8vw,7rem)] leading-none"
        style={{
          // Subtle brand glow behind each glyph so the wordmark feels
          // luminous rather than flat-white.
          textShadow:
            '0 0 24px rgba(255, 255, 255, 0.18), 0 0 60px rgba(214, 152, 28, 0.18)',
        }}
      >
        {letters.map((ch, i) => (
          <span
            key={`${ch}-${i}`}
            className="splash-letter"
            style={{ animationDelay: `${i * 75}ms` }}
          >
            {ch}
          </span>
        ))}
      </h1>

      {/* ---------- Subtitle ---------- */}
      {resolvedSubtitle && (
        <div className="relative mt-6 sm:mt-8">
          <span className="font-display-serif splash-royal text-[clamp(1.4rem,3.4vw,2.6rem)]">
            {resolvedSubtitle}
          </span>
        </div>
      )}

      {/* ---------- Skip hint ---------- */}
      {skippable && (
        <p className="absolute bottom-8 right-10 text-[11px] tracking-[0.3em] uppercase text-white/40">
          Press any key to skip
        </p>
      )}
    </div>
  );
}

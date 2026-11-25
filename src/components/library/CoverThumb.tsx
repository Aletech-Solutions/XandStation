import { useEffect, useMemo, useState } from 'react';

interface CoverThumbProps {
  src?: string;
  /**
   * Optional ordered list of fallback URLs to try if `src` (or an earlier
   * fallback) fails to load. Used heavily for Steam search results where
   * `library_600x900.jpg` 404s for indie titles and we need to fall through
   * to the capsule and finally the header banner.
   */
  fallbacks?: string[];
  title: string;
  className?: string;
}

/**
 * Cover thumbnail that gracefully falls back to a letter placeholder when
 * all candidate URLs fail to load. Critical for offline-first UX and for
 * Steam search results where not every app has a portrait box-art uploaded.
 */
export function CoverThumb({ src, fallbacks, title, className = '' }: CoverThumbProps) {
  // Build a single candidate list: primary src first, then fallbacks. We
  // memoize so a new identity on every render doesn't reset the index.
  const candidates = useMemo(() => {
    const list: string[] = [];
    if (src) list.push(src);
    for (const f of fallbacks ?? []) {
      if (f && !list.includes(f)) list.push(f);
    }
    return list;
  }, [src, fallbacks]);

  const [idx, setIdx] = useState(0);

  // Reset to the first candidate whenever the candidate list changes so
  // re-running a search with new results doesn't show a stale failure.
  useEffect(() => {
    setIdx(0);
  }, [candidates]);

  const current = candidates[idx];

  if (!current) {
    return (
      <div
        className={`flex items-center justify-center bg-gradient-to-br from-zinc-800 to-zinc-900 ${className}`}
      >
        <span className="text-zinc-600 font-bold select-none">
          {title.charAt(0).toUpperCase()}
        </span>
      </div>
    );
  }

  // Wrap the image in a relatively-positioned container so a blurred copy
  // of the source fills any aspect-ratio gap. This way a wide Steam
  // capsule or RAWG landscape thumbnail sits centered inside the parent's
  // (often portrait) frame instead of being cropped down to a thin
  // vertical strip. Portrait sources fill exactly with no blur visible.
  const onLoadError = () => {
    setIdx((i) => (i + 1 < candidates.length ? i + 1 : i + 1));
  };

  return (
    <div className={`relative overflow-hidden bg-zinc-900 ${className}`}>
      <img
        key={`${current}-bg`}
        src={current}
        aria-hidden
        className="absolute inset-0 w-full h-full object-cover scale-110 blur-md opacity-60 pointer-events-none"
        draggable={false}
        onError={onLoadError}
      />
      <img
        key={current}
        src={current}
        alt={title}
        className="absolute inset-0 w-full h-full object-contain"
        draggable={false}
        onError={onLoadError}
      />
    </div>
  );
}

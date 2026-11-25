import { useEffect, useState } from 'react';

/**
 * Reports navigator.onLine status reactively. The whole library works
 * offline (covers and hero images are cached locally on disk via Tauri's
 * asset protocol), so this is only used to soften messages on features
 * that genuinely need the network — primarily metadata search.
 */
export function useOnline(): boolean {
  const [online, setOnline] = useState(() =>
    typeof navigator !== 'undefined' ? navigator.onLine : true
  );

  useEffect(() => {
    const goOnline = () => setOnline(true);
    const goOffline = () => setOnline(false);

    window.addEventListener('online', goOnline);
    window.addEventListener('offline', goOffline);

    return () => {
      window.removeEventListener('online', goOnline);
      window.removeEventListener('offline', goOffline);
    };
  }, []);

  return online;
}

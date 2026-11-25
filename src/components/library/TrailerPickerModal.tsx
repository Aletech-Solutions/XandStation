import { useEffect, useRef, useState } from 'react';
import {
  Search,
  Loader2,
  Download,
  Check,
  Play,
  AlertTriangle,
  Eye,
} from 'lucide-react';
import { api } from '../../api';
import { clearTrailerPathCache } from '../../hooks/useFocusedTrailer';
import { Modal } from '../ui/Modal';
import { Button } from '../ui/Button';
import { Input } from '../ui/Input';
import type { Game, TrailerSearchResult } from '../../types';

interface TrailerPickerModalProps {
  open: boolean;
  onClose: () => void;
  game: Game;
  /** Called after a trailer is successfully saved to disk. */
  onDownloaded?: () => void;
}

/** Format seconds as m:ss */
function fmtDuration(secs: number): string {
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return `${m}:${String(s).padStart(2, '0')}`;
}

/** Format view count as "1.2M views" */
function fmtViews(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M views`;
  if (n >= 1_000) return `${Math.round(n / 1_000)}K views`;
  return `${n} views`;
}

export function TrailerPickerModal({
  open,
  onClose,
  game,
  onDownloaded,
}: TrailerPickerModalProps) {
  const defaultQuery = `${game.title} official game trailer`;

  const [query, setQuery] = useState(defaultQuery);
  const [searching, setSearching] = useState(false);
  const [searchError, setSearchError] = useState('');
  const [results, setResults] = useState<TrailerSearchResult[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [downloading, setDownloading] = useState(false);
  const [downloadError, setDownloadError] = useState('');
  const [done, setDone] = useState(false);

  const searchInputRef = useRef<HTMLInputElement>(null);

  // Reset and auto-search whenever the modal opens.
  useEffect(() => {
    if (!open) return;
    setQuery(defaultQuery);
    setResults([]);
    setSelectedId(null);
    setSearchError('');
    setDownloadError('');
    setDone(false);
    setDownloading(false);
    // Auto-trigger search after a short delay (allows the modal to mount).
    const t = setTimeout(() => runSearch(defaultQuery), 100);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const runSearch = async (q: string) => {
    const trimmed = q.trim();
    if (!trimmed) return;
    setSearching(true);
    setSearchError('');
    setResults([]);
    setSelectedId(null);
    setDone(false);
    setDownloadError('');
    try {
      const res = await api.trailers.search(game.id, trimmed);
      setResults(res);
    } catch (e: unknown) {
      setSearchError(e instanceof Error ? e.message : String(e));
    } finally {
      setSearching(false);
    }
  };

  const handleDownload = async () => {
    const pick = results.find((r) => r.id === selectedId);
    if (!pick) return;
    setDownloading(true);
    setDownloadError('');
    try {
      await api.trailers.downloadByUrl(game.id, pick.webpage_url);
      clearTrailerPathCache();
      setDone(true);
      onDownloaded?.();
    } catch (e: unknown) {
      setDownloadError(e instanceof Error ? e.message : String(e));
    } finally {
      setDownloading(false);
    }
  };

  const selected = results.find((r) => r.id === selectedId);

  return (
    <Modal open={open} onClose={onClose} title={`Pick Trailer — ${game.title}`} size="xl">
      <div className="space-y-4">
        {/* Search bar */}
        <div className="flex gap-2">
          <div className="flex-1">
            <Input
              ref={searchInputRef}
              placeholder="Search query…"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') runSearch(query);
              }}
            />
          </div>
          <Button
            onClick={() => runSearch(query)}
            disabled={searching || !query.trim()}
          >
            {searching ? (
              <Loader2 size={14} className="animate-spin mr-2" />
            ) : (
              <Search size={14} className="mr-2" />
            )}
            {searching ? 'Searching…' : 'Search'}
          </Button>
        </div>

        {/* Error from search */}
        {searchError && (
          <div className="flex items-start gap-2 bg-red-900/30 border border-red-700/50 rounded-xl px-3 py-2.5 text-xs text-red-300">
            <AlertTriangle size={13} className="shrink-0 mt-0.5" />
            <span>{searchError}</span>
          </div>
        )}

        {/* Results grid */}
        {results.length > 0 && (
          <div className="grid grid-cols-2 gap-3 max-h-[26rem] overflow-y-auto pr-1">
            {results.map((r) => {
              const active = r.id === selectedId;
              return (
                <button
                  key={r.id}
                  type="button"
                  onClick={() => {
                    setSelectedId(active ? null : r.id);
                    setDone(false);
                    setDownloadError('');
                  }}
                  className={[
                    'text-left rounded-xl overflow-hidden border transition-all duration-150',
                    active
                      ? 'border-violet-500 ring-2 ring-violet-500/40 bg-violet-900/20'
                      : 'border-zinc-800 hover:border-zinc-600 bg-zinc-900/40',
                  ].join(' ')}
                >
                  {/* Thumbnail */}
                  <div className="relative aspect-video bg-zinc-800 overflow-hidden">
                    {r.thumbnail_url ? (
                      <img
                        src={r.thumbnail_url}
                        alt=""
                        className="w-full h-full object-cover"
                        draggable={false}
                      />
                    ) : (
                      <div className="w-full h-full flex items-center justify-center">
                        <Play size={28} className="text-zinc-600" />
                      </div>
                    )}
                    {/* Duration badge */}
                    {r.duration_seconds != null && (
                      <span className="absolute bottom-1.5 right-1.5 bg-black/80 text-white text-[10px] font-mono px-1.5 py-0.5 rounded">
                        {fmtDuration(r.duration_seconds)}
                      </span>
                    )}
                    {/* Selected checkmark */}
                    {active && (
                      <span className="absolute top-1.5 left-1.5 w-6 h-6 bg-violet-500 rounded-full flex items-center justify-center shadow-lg">
                        <Check size={12} className="text-white" />
                      </span>
                    )}
                  </div>
                  {/* Metadata */}
                  <div className="p-2.5">
                    <p className="text-xs font-medium text-zinc-100 line-clamp-2 leading-snug">
                      {r.title}
                    </p>
                    <div className="flex items-center gap-2 mt-1">
                      {r.channel && (
                        <span className="text-[10px] text-zinc-500 truncate">
                          {r.channel}
                        </span>
                      )}
                      {r.view_count != null && (
                        <span className="text-[10px] text-zinc-600 shrink-0 flex items-center gap-0.5">
                          <Eye size={9} />
                          {fmtViews(r.view_count)}
                        </span>
                      )}
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
        )}

        {/* Empty state after search */}
        {!searching && results.length === 0 && !searchError && (
          <div className="text-center text-sm text-zinc-500 py-8">
            {query.trim()
              ? 'No results — try a different search query.'
              : 'Enter a search query above.'}
          </div>
        )}

        {/* Success banner */}
        {done && (
          <div className="flex items-center gap-2 bg-emerald-900/30 border border-emerald-700/50 rounded-xl px-3 py-2.5 text-xs text-emerald-300">
            <Check size={13} />
            Trailer downloaded successfully!
          </div>
        )}

        {/* Download error */}
        {downloadError && (
          <div className="flex items-start gap-2 bg-red-900/30 border border-red-700/50 rounded-xl px-3 py-2.5 text-xs text-red-300">
            <AlertTriangle size={13} className="shrink-0 mt-0.5" />
            <span>{downloadError}</span>
          </div>
        )}

        {/* Footer actions */}
        <div className="flex items-center gap-3 pt-1">
          <Button
            onClick={handleDownload}
            disabled={!selectedId || downloading || done}
          >
            {downloading ? (
              <Loader2 size={14} className="animate-spin mr-2" />
            ) : done ? (
              <Check size={14} className="mr-2" />
            ) : (
              <Download size={14} className="mr-2" />
            )}
            {downloading
              ? 'Downloading…'
              : done
                ? 'Downloaded'
                : selected
                  ? `Download "${selected.title.slice(0, 30)}${selected.title.length > 30 ? '…' : ''}"`
                  : 'Select a video above'}
          </Button>
          <Button variant="secondary" onClick={onClose} className="ml-auto">
            {done ? 'Close' : 'Cancel'}
          </Button>
        </div>
      </div>
    </Modal>
  );
}

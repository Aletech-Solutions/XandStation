import { useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { Search, Check, Loader, WifiOff, ImagePlus } from 'lucide-react';
import type { MetadataSearchResult } from '../../types';
import { api } from '../../api';
import { useLibraryStore } from '../../store';
import { useOnline } from '../../hooks/useOnline';
import { assetUrl } from '../../utils/assetUrl';
import { Modal } from '../ui/Modal';
import { Button } from '../ui/Button';
import { ProviderSelect } from './ProviderSelect';
import { CoverThumb } from './CoverThumb';

const IMAGE_FILTERS = [
  { name: 'Image', extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp'] },
];

interface MetadataSearchModalProps {
  open: boolean;
  onClose: () => void;
  gameId: string;
  gameTitle: string;
}

export function MetadataSearchModal({
  open: isOpen,
  onClose,
  gameId,
  gameTitle,
}: MetadataSearchModalProps) {
  const { loadGames } = useLibraryStore();
  const online = useOnline();
  const [provider, setProvider] = useState('steam');
  const [query, setQuery] = useState(gameTitle);
  const [results, setResults] = useState<MetadataSearchResult[]>([]);
  const [searching, setSearching] = useState(false);
  const [applying, setApplying] = useState<string | null>(null);
  const [applied, setApplied] = useState<string | null>(null);
  const [error, setError] = useState('');
  const [settingCustom, setSettingCustom] = useState<'cover' | 'hero' | null>(null);
  const [customApplied, setCustomApplied] = useState<'cover' | 'hero' | null>(null);
  const [customPreview, setCustomPreview] = useState<{ cover?: string; hero?: string }>({});

  const handleSearch = async () => {
    if (!query.trim()) return;
    setError('');
    setApplied(null);
    setSearching(true);
    try {
      const res = await api.metadata.search(query, provider);
      setResults(res);
      if (res.length === 0) setError('No results found');
    } catch (e: unknown) {
      setResults([]);
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSearching(false);
    }
  };

  const handleApply = async (result: MetadataSearchResult) => {
    setApplying(result.external_id);
    setError('');
    try {
      await api.metadata.apply(gameId, result.provider, result.external_id);
      await loadGames();
      setApplied(result.external_id);
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setApplying(null);
    }
  };

  const handlePickCustomImage = async (kind: 'cover' | 'hero') => {
    setError('');
    try {
      const selected = await openDialog({ multiple: false, filters: IMAGE_FILTERS });
      if (typeof selected !== 'string') return;
      setSettingCustom(kind);
      const game = await api.metadata.setCustomImage(gameId, selected, kind);
      await loadGames();
      setCustomPreview((prev) => ({
        ...prev,
        [kind]: kind === 'cover' ? game.cover_image_path : game.hero_image_path,
      }));
      setCustomApplied(kind);
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSettingCustom(null);
    }
  };

  return (
    <Modal open={isOpen} onClose={onClose} title="Search Metadata" size="lg">
      <div className="space-y-4">
        {!online && (
          <div className="flex items-start gap-2 bg-amber-950/30 border border-amber-800/50 rounded-xl px-3 py-2 text-xs text-amber-200">
            <WifiOff size={14} className="shrink-0 mt-0.5" />
            <div>
              <strong className="text-amber-100">You appear to be offline.</strong> Metadata
              search needs an internet connection. Your library, covers already saved, and game
              launching all keep working.
            </div>
          </div>
        )}
        <ProviderSelect value={provider} onChange={setProvider} />

        <div className="flex gap-2">
          <input
            className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:outline-none focus:ring-2 focus:ring-violet-500/70"
            placeholder={
              provider === 'steam'
                ? 'Game title or Steam store URL…'
                : 'Search game title…'
            }
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && handleSearch()}
          />
          <Button onClick={handleSearch} disabled={searching}>
            {searching ? <Loader size={16} className="animate-spin" /> : <Search size={16} />}
            Search
          </Button>
        </div>
        {provider === 'steam' && (
          <p className="text-xs text-zinc-500 -mt-2">
            Tip: paste a Steam store URL (or just an app id) to skip the search and identify
            instantly.
          </p>
        )}

        {error && <p className="text-sm text-red-400">{error}</p>}

        {results.length > 0 && (
          <ul className="space-y-2 max-h-80 overflow-y-auto pr-1">
            {results.map((r) => (
              <li
                key={`${r.provider}:${r.external_id}`}
                className="flex items-center gap-3 bg-zinc-800/60 border border-zinc-700/50 rounded-xl p-3"
              >
                <CoverThumb
                  src={r.cover_url}
                  fallbacks={r.cover_url_fallbacks}
                  title={r.title}
                  className="w-10 h-14 rounded-lg shrink-0"
                />
                
                <div className="flex-1 min-w-0">
                  <p className="text-sm font-semibold text-zinc-100 truncate">{r.title}</p>
                  <p className="text-xs text-zinc-500">
                    {r.release_year ?? 'Unknown year'} · {r.provider.toUpperCase()}
                  </p>
                </div>
                <Button
                  variant={applied === r.external_id ? 'ghost' : 'secondary'}
                  size="sm"
                  className="shrink-0"
                  onClick={() => handleApply(r)}
                  disabled={applying === r.external_id || applied === r.external_id}
                >
                  {applying === r.external_id ? (
                    <Loader size={14} className="animate-spin" />
                  ) : applied === r.external_id ? (
                    <>
                      <Check size={14} />
                      Applied
                    </>
                  ) : (
                    'Apply'
                  )}
                </Button>
              </li>
            ))}
          </ul>
        )}

        <div className="border-t border-zinc-800 pt-4">
          <p className="text-xs font-semibold text-zinc-300 mb-1">Or use your own image</p>
          <p className="text-xs text-zinc-500 mb-3">
            Point at a local file instead of enriching from an online source. It's copied into
            Xandstation and won't be overwritten unless you apply metadata or pick a new one.
          </p>
          <div className="flex gap-3">
            {(['cover', 'hero'] as const).map((kind) => {
              const preview = customPreview[kind];
              return (
                <div key={kind} className="flex items-center gap-2">
                  {preview && (
                    <img
                      src={assetUrl(preview)}
                      alt={`${kind} preview`}
                      className={kind === 'cover' ? 'w-8 h-11 rounded object-cover' : 'w-14 h-8 rounded object-cover'}
                    />
                  )}
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => handlePickCustomImage(kind)}
                    disabled={settingCustom === kind}
                  >
                    {settingCustom === kind ? (
                      <Loader size={14} className="animate-spin" />
                    ) : customApplied === kind ? (
                      <Check size={14} />
                    ) : (
                      <ImagePlus size={14} />
                    )}
                    {kind === 'cover' ? 'Choose Cover' : 'Choose Hero'}
                  </Button>
                </div>
              );
            })}
          </div>
        </div>

        <div className="flex justify-end pt-2">
          <Button variant="secondary" onClick={onClose}>
            Close
          </Button>
        </div>
      </div>
    </Modal>
  );
}

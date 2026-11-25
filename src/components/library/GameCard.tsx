import { Heart, Play, Clock, Cloud, Loader2 } from 'lucide-react';
import type { Game } from '../../types';
import { formatPlayTime } from '../../hooks/usePlayTime';
import { gameThumbnailUrl } from '../../utils/gameImages';

interface GameCardProps {
  game: Game;
  selected: boolean;
  onSelect: () => void;
  onLaunch: () => void;
  onToggleFavorite: () => void;
}

export function GameCard({ game, selected, onSelect, onLaunch, onToggleFavorite }: GameCardProps) {
  // Walk cover -> hero -> screenshot so the tile is never blank when a
  // particular Steam title doesn't have a portrait box-art uploaded.
  const thumb = gameThumbnailUrl(game);
  return (
    <div
      onClick={onSelect}
      onDoubleClick={onLaunch}
      className={`
        group relative rounded-xl overflow-hidden cursor-pointer
        border-2 transition-all duration-200
        ${selected
          ? 'border-violet-500 ring-2 ring-violet-500/30 scale-[1.01]'
          : 'border-zinc-700/50 hover:border-zinc-500 hover:scale-[1.01]'}
        bg-zinc-800/80
      `}
    >
      {/* Cover image / placeholder */}
      <div className="relative aspect-[3/4] bg-zinc-900 overflow-hidden">
        {thumb ? (
          <>
            {/* Blurred backdrop bleeds out the source so wide capsules
                (Steam header.jpg, RAWG landscape art) center inside the
                3:4 frame instead of being cropped to a thin strip. */}
            <img
              src={thumb}
              aria-hidden
              className="absolute inset-0 w-full h-full object-cover scale-110 blur-2xl opacity-60 pointer-events-none"
              draggable={false}
            />
            <img
              src={thumb}
              alt={game.title}
              className="absolute inset-0 w-full h-full object-contain"
              draggable={false}
            />
          </>
        ) : (
          <div className="w-full h-full flex items-center justify-center bg-gradient-to-br from-zinc-800 to-zinc-900">
            <span className="text-4xl font-bold text-zinc-600 select-none">
              {game.title.charAt(0).toUpperCase()}
            </span>
          </div>
        )}

        {/* Hover overlay */}
        <div className="absolute inset-0 bg-black/0 group-hover:bg-black/40 transition-colors flex items-center justify-center opacity-0 group-hover:opacity-100">
          <button
            onClick={(e) => {
              e.stopPropagation();
              onLaunch();
            }}
            className="bg-violet-600 hover:bg-violet-500 text-white rounded-full p-3 shadow-xl transition-all scale-90 group-hover:scale-100"
          >
            <Play size={22} fill="currentColor" />
          </button>
        </div>

        {/* Favorite */}
        <button
          onClick={(e) => {
            e.stopPropagation();
            onToggleFavorite();
          }}
          className={`
            absolute top-2 right-2 p-1.5 rounded-full transition-colors
            ${game.is_favorite
              ? 'text-red-400 bg-black/60'
              : 'text-zinc-500 bg-black/40 opacity-0 group-hover:opacity-100'}
          `}
        >
          <Heart size={14} fill={game.is_favorite ? 'currentColor' : 'none'} />
        </button>

        {/* Platform badge */}
        <span className="absolute bottom-2 left-2 text-xs bg-black/70 text-zinc-300 px-2 py-0.5 rounded-full">
          {game.platform}
        </span>

        {/* Storage status badge */}
        {game.storage_status === 'archived' && (
          <span className="absolute top-2 left-2 flex items-center gap-1 text-[11px] bg-sky-500/80 text-white px-2 py-0.5 rounded-full">
            <Cloud size={11} /> Archived
          </span>
        )}
        {game.storage_status === 'transferring' && (
          <span className="absolute top-2 left-2 flex items-center gap-1 text-[11px] bg-amber-500/80 text-white px-2 py-0.5 rounded-full">
            <Loader2 size={11} className="animate-spin" /> Transfer
          </span>
        )}
      </div>

      {/* Info */}
      <div className="p-3">
        <h3 className="text-sm font-semibold text-zinc-100 truncate leading-tight">
          {game.title}
        </h3>
        {game.play_time_seconds > 0 && (
          <div className="flex items-center gap-1 mt-1 text-xs text-zinc-500">
            <Clock size={11} />
            <span>{formatPlayTime(game.play_time_seconds)}</span>
          </div>
        )}
      </div>
    </div>
  );
}

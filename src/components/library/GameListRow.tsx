import { Heart, Play, Clock } from 'lucide-react';
import type { Game } from '../../types';
import { formatPlayTime, formatLastPlayed } from '../../hooks/usePlayTime';
import { gameThumbnailUrl } from '../../utils/gameImages';

interface GameListRowProps {
  game: Game;
  selected: boolean;
  onSelect: () => void;
  onLaunch: () => void;
  onToggleFavorite: () => void;
}

export function GameListRow({ game, selected, onSelect, onLaunch, onToggleFavorite }: GameListRowProps) {
  const thumb = gameThumbnailUrl(game);
  return (
    <div
      onClick={onSelect}
      onDoubleClick={onLaunch}
      className={`
        group flex items-center gap-4 px-4 py-3 rounded-xl cursor-pointer transition-all
        border-2
        ${selected
          ? 'border-violet-500/60 bg-violet-500/10'
          : 'border-transparent hover:bg-zinc-800/60'}
      `}
    >
      {/* Thumbnail */}
      <div className="relative w-12 h-16 rounded-lg overflow-hidden shrink-0 bg-zinc-900">
        {thumb ? (
          <>
            <img
              src={thumb}
              aria-hidden
              className="absolute inset-0 w-full h-full object-cover scale-110 blur-md opacity-60 pointer-events-none"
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
            <span className="text-lg font-bold text-zinc-600">
              {game.title.charAt(0).toUpperCase()}
            </span>
          </div>
        )}
      </div>

      {/* Details */}
      <div className="flex-1 min-w-0">
        <div className="flex items-center gap-2">
          <h3 className="font-semibold text-zinc-100 truncate">{game.title}</h3>
          {game.is_favorite && <Heart size={13} className="text-red-400 shrink-0" fill="currentColor" />}
        </div>
        <div className="flex items-center gap-3 mt-1 text-xs text-zinc-500">
          <span className="bg-zinc-700 px-2 py-0.5 rounded-full">{game.platform}</span>
          {game.genres.length > 0 && <span>{game.genres.slice(0, 2).join(', ')}</span>}
        </div>
      </div>

      {/* Stats */}
      <div className="hidden sm:flex flex-col items-end gap-1 text-xs text-zinc-500 shrink-0">
        {game.play_time_seconds > 0 && (
          <div className="flex items-center gap-1">
            <Clock size={11} />
            <span>{formatPlayTime(game.play_time_seconds)}</span>
          </div>
        )}
        <span>{formatLastPlayed(game.last_played_at)}</span>
      </div>

      {/* Actions */}
      <div className="flex items-center gap-1 opacity-0 group-hover:opacity-100 transition-opacity shrink-0">
        <button
          onClick={(e) => {
            e.stopPropagation();
            onToggleFavorite();
          }}
          className={`p-1.5 rounded-lg transition-colors ${game.is_favorite ? 'text-red-400' : 'text-zinc-500 hover:text-red-400'}`}
        >
          <Heart size={15} fill={game.is_favorite ? 'currentColor' : 'none'} />
        </button>
        <button
          onClick={(e) => {
            e.stopPropagation();
            onLaunch();
          }}
          className="p-1.5 rounded-lg bg-violet-600 hover:bg-violet-500 text-white transition-colors"
        >
          <Play size={15} fill="currentColor" />
        </button>
      </div>
    </div>
  );
}

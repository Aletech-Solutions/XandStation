import { useState } from 'react';
import {
  Play,
  Settings,
  Trash2,
  Clock,
  Calendar,
  Heart,
  ChevronRight,
  AlertCircle,
  Database,
} from 'lucide-react';
import type { Game } from '../../types';
import { useLibraryStore } from '../../store';
import { formatPlayTime, formatLastPlayed } from '../../hooks/usePlayTime';
import { Button } from '../ui/Button';
import { Spinner } from '../ui/Spinner';
import { assetUrl } from '../../utils/assetUrl';
import { gameBackgroundUrl, gameThumbnailUrl } from '../../utils/gameImages';
import { RichDescription } from './RichDescription';
import { PlayWithBar } from '../controller/InputDevice';

interface GameDetailProps {
  game: Game;
  onEditClick: () => void;
  onScriptsClick: () => void;
  onIdentifyClick: () => void;
}

export function GameDetail({ game, onEditClick, onScriptsClick, onIdentifyClick }: GameDetailProps) {
  const { launchGame, isLaunching, launchError, toggleFavorite, deleteGame } = useLibraryStore();
  const [confirmDelete, setConfirmDelete] = useState(false);
  const heroSrc = gameBackgroundUrl(game);
  const coverSrc = gameThumbnailUrl(game);
  const screenshots = (game.screenshots ?? []).filter(Boolean);

  return (
    <div className="flex flex-col h-full">
      {/* Hero / cover */}
      <div className="relative h-48 bg-zinc-900 overflow-hidden shrink-0">
        {heroSrc ? (
          <img
            src={heroSrc}
            alt=""
            className="w-full h-full object-cover"
            draggable={false}
          />
        ) : (
          <div className="w-full h-full bg-gradient-to-br from-violet-900/40 to-zinc-900" />
        )}
        <div className="absolute inset-0 bg-gradient-to-t from-zinc-900 via-zinc-900/50 to-transparent" />

        {/* Cover thumbnail */}
        <div className="absolute bottom-4 left-4 w-20 h-28 rounded-lg overflow-hidden border-2 border-zinc-700 shadow-xl bg-zinc-900">
          {coverSrc ? (
            <>
              <img
                src={coverSrc}
                aria-hidden
                className="absolute inset-0 w-full h-full object-cover scale-110 blur-md opacity-60 pointer-events-none"
              />
              <img
                src={coverSrc}
                alt={game.title}
                className="absolute inset-0 w-full h-full object-contain"
              />
            </>
          ) : (
            <div className="w-full h-full flex items-center justify-center bg-gradient-to-br from-zinc-800 to-zinc-900">
              <span className="text-2xl font-bold text-zinc-600">
                {game.title.charAt(0).toUpperCase()}
              </span>
            </div>
          )}
        </div>
      </div>

      {/* Scrollable content */}
      <div className="flex-1 overflow-y-auto px-5 py-4 space-y-5">
        {/* Title row */}
        <div>
          <div className="flex items-start justify-between gap-2">
            <h1 className="text-xl font-bold text-zinc-100 leading-tight">{game.title}</h1>
            <button
              onClick={() => toggleFavorite(game.id)}
              className={`mt-0.5 shrink-0 p-1.5 rounded-lg transition-colors ${
                game.is_favorite ? 'text-red-400' : 'text-zinc-500 hover:text-red-400'
              }`}
            >
              <Heart size={18} fill={game.is_favorite ? 'currentColor' : 'none'} />
            </button>
          </div>

          {/* Badges */}
          <div className="flex flex-wrap gap-2 mt-2">
            <span className="text-xs bg-violet-600/30 text-violet-300 border border-violet-600/40 px-2 py-0.5 rounded-full">
              {game.platform}
            </span>
            {game.genres.map((g) => (
              <span
                key={g}
                className="text-xs bg-zinc-700/60 text-zinc-300 border border-zinc-600/50 px-2 py-0.5 rounded-full"
              >
                {g}
              </span>
            ))}
          </div>
        </div>

        {/* Launch error */}
        {launchError && (
          <div className="flex items-start gap-2 bg-red-900/30 border border-red-700/50 rounded-lg px-3 py-2 text-sm text-red-300">
            <AlertCircle size={16} className="shrink-0 mt-0.5" />
            <span>{launchError}</span>
          </div>
        )}

        {/* Play stats */}
        <div className="grid grid-cols-2 gap-3">
          <div className="bg-zinc-800/60 rounded-xl p-3 border border-zinc-700/50">
            <div className="flex items-center gap-1.5 text-zinc-400 text-xs mb-1">
              <Clock size={12} />
              <span>Play Time</span>
            </div>
            <span className="text-zinc-100 font-semibold">
              {formatPlayTime(game.play_time_seconds)}
            </span>
          </div>
          <div className="bg-zinc-800/60 rounded-xl p-3 border border-zinc-700/50">
            <div className="flex items-center gap-1.5 text-zinc-400 text-xs mb-1">
              <Calendar size={12} />
              <span>Last Played</span>
            </div>
            <span className="text-zinc-100 font-semibold text-sm">
              {formatLastPlayed(game.last_played_at)}
            </span>
          </div>
        </div>

        {/* Description */}
        {(game.description_html || game.description) && (
          <div>
            <h3 className="text-xs font-semibold text-zinc-400 uppercase tracking-wider mb-2">About</h3>
            {game.description_html ? (
              <div className="max-h-72 overflow-y-auto pr-1 -mr-1">
                <RichDescription html={game.description_html} />
              </div>
            ) : (
              <p className="text-sm text-zinc-300 leading-relaxed line-clamp-4">
                {game.description}
              </p>
            )}
          </div>
        )}

        {/* Screenshots strip — cached locally so it works offline. */}
        {screenshots.length > 0 && (
          <div>
            <h3 className="text-xs font-semibold text-zinc-400 uppercase tracking-wider mb-2">
              Screenshots
            </h3>
            <div
              className="flex gap-2 overflow-x-auto pb-2 -mx-1 px-1"
              style={{ scrollbarWidth: 'none' }}
            >
              {screenshots.map((shot, idx) => {
                const url = assetUrl(shot);
                if (!url) return null;
                return (
                  <img
                    key={shot + idx}
                    src={url}
                    alt={`${game.title} screenshot ${idx + 1}`}
                    className="h-24 w-auto rounded-md shrink-0 object-cover border border-zinc-700/50"
                    draggable={false}
                  />
                );
              })}
            </div>
          </div>
        )}

        {/* Dev / pub */}
        {(game.developers.length > 0 || game.publishers.length > 0) && (
          <div className="space-y-2">
            {game.developers.length > 0 && (
              <div>
                <span className="text-xs text-zinc-500 uppercase tracking-wider">Developer</span>
                <p className="text-sm text-zinc-300">{game.developers.join(', ')}</p>
              </div>
            )}
            {game.publishers.length > 0 && (
              <div>
                <span className="text-xs text-zinc-500 uppercase tracking-wider">Publisher</span>
                <p className="text-sm text-zinc-300">{game.publishers.join(', ')}</p>
              </div>
            )}
            {game.release_year && (
              <div>
                <span className="text-xs text-zinc-500 uppercase tracking-wider">Released</span>
                <p className="text-sm text-zinc-300">{game.release_year}</p>
              </div>
            )}
          </div>
        )}

        {/* Executable */}
        <div className="bg-zinc-800/40 rounded-lg p-3 border border-zinc-700/30">
          <h3 className="text-xs font-semibold text-zinc-400 uppercase tracking-wider mb-2">
            Launch Configuration
          </h3>
          <p className="text-xs text-zinc-400 font-mono truncate">{game.executable_path}</p>
          {game.launch_arguments && (
            <p className="text-xs text-zinc-500 font-mono mt-1 truncate">
              Args: {game.launch_arguments}
            </p>
          )}
        </div>

        {/* Actions */}
        <div className="space-y-2">
          <button
            onClick={onIdentifyClick}
            className="w-full flex items-center justify-between px-3 py-2.5 rounded-lg bg-violet-600/10 hover:bg-violet-600/20 border border-violet-700/40 transition-colors"
          >
            <span className="text-sm text-violet-300 font-medium">Identify / Fetch Metadata</span>
            <Database size={15} className="text-violet-500" />
          </button>
          <button
            onClick={onScriptsClick}
            className="w-full flex items-center justify-between px-3 py-2.5 rounded-lg bg-zinc-800/60 hover:bg-zinc-700/60 border border-zinc-700/50 transition-colors"
          >
            <span className="text-sm text-zinc-300">Pre/Post Scripts</span>
            <ChevronRight size={16} className="text-zinc-500" />
          </button>
          <button
            onClick={onEditClick}
            className="w-full flex items-center justify-between px-3 py-2.5 rounded-lg bg-zinc-800/60 hover:bg-zinc-700/60 border border-zinc-700/50 transition-colors"
          >
            <span className="text-sm text-zinc-300">Edit Game</span>
            <Settings size={15} className="text-zinc-500" />
          </button>
        </div>

        {/* Delete */}
        <div className="pt-2">
          {confirmDelete ? (
            <div className="flex gap-2">
              <Button
                variant="danger"
                size="sm"
                className="flex-1"
                onClick={() => deleteGame(game.id)}
              >
                Confirm Delete
              </Button>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setConfirmDelete(false)}
              >
                Cancel
              </Button>
            </div>
          ) : (
            <button
              onClick={() => setConfirmDelete(true)}
              className="flex items-center gap-2 text-xs text-zinc-600 hover:text-red-400 transition-colors"
            >
              <Trash2 size={13} />
              Remove from library
            </button>
          )}
        </div>
      </div>

      {/* Launch button */}
      <div className="px-5 py-4 border-t border-zinc-800 shrink-0 space-y-3">
        <PlayWithBar gameId={game.id} />
        <Button
          size="lg"
          className="w-full justify-center"
          onClick={() => launchGame(game.id)}
          disabled={isLaunching}
        >
          {isLaunching ? (
            <>
              <Spinner size={18} />
              Launching…
            </>
          ) : (
            <>
              <Play size={18} fill="currentColor" />
              Play
            </>
          )}
        </Button>
      </div>
    </div>
  );
}

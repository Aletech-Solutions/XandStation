import { useEffect, useState } from 'react';
import { motion } from 'framer-motion';
import { Star, Gamepad2 } from 'lucide-react';
import type { Game } from '../../types';
import { gameThumbnailUrl } from '../../utils/gameImages';

interface BigPictureCardProps {
  game: Game;
  focused: boolean;
  running?: boolean;
}

const springTransition = { type: 'spring' as const, stiffness: 350, damping: 28 };

/**
 * PS5-style cover tile with Framer Motion spring physics.
 * The focused tile lifts and scales up with a spring feel;
 * non-focused tiles settle back down smoothly.
 */
export function BigPictureCard({ game, focused, running = false }: BigPictureCardProps) {
  const thumb = gameThumbnailUrl(game);
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [thumb]);

  return (
    <motion.div
      layout
      animate={{
        scale: focused ? 1.08 : 1,
        y: focused ? -12 : 0,
        opacity: focused ? 1 : 0.7,
      }}
      transition={springTransition}
      className={[
        'relative rounded-xl overflow-hidden select-none',
        'aspect-[16/9] w-full bg-zinc-800/80',
        focused
          ? 'shadow-[0_18px_50px_rgba(0,0,0,0.65)] ring-2 ring-white z-10'
          : 'ring-1 ring-white/5 hover:opacity-100',
      ].join(' ')}
    >
      {thumb && !failed ? (
        <img
          src={thumb}
          alt={game.title}
          className="w-full h-full object-cover"
          draggable={false}
          onError={() => setFailed(true)}
        />
      ) : (
        <div className="w-full h-full flex items-center justify-center bg-gradient-to-br from-zinc-700 to-zinc-900">
          <span className="text-5xl font-extrabold text-zinc-500 select-none">
            {game.title.charAt(0).toUpperCase()}
          </span>
        </div>
      )}

      {!focused && (
        <div className="absolute inset-0 bg-gradient-to-t from-black/50 via-transparent to-transparent" />
      )}

      <div className="absolute top-1.5 right-1.5 flex items-center gap-1">
        {game.controller_friendly === true && (
          <div className="bg-black/55 rounded-md p-1 backdrop-blur-sm" title="Controller friendly">
            <Gamepad2 size={12} className="text-emerald-400" />
          </div>
        )}
        {game.is_favorite && (
          <div className="bg-black/55 rounded-md p-1 backdrop-blur-sm">
            <Star size={12} className="text-yellow-300" fill="currentColor" />
          </div>
        )}
      </div>

      {running && (
        <div className="absolute top-1.5 left-1.5 bg-emerald-500/90 rounded-md px-1.5 py-0.5 flex items-center gap-1 shadow-md">
          <span className="w-1.5 h-1.5 rounded-full bg-white animate-pulse" />
          <span className="text-white text-[10px] font-bold tracking-wide">PLAYING</span>
        </div>
      )}
    </motion.div>
  );
}

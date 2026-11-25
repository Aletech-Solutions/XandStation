import { useCallback, useState } from 'react';
import { Plus, User } from 'lucide-react';
import { useLibraryStore } from '../store';
import { useController, useGamepad } from '../hooks/useController';
import { assetUrl } from '../utils/assetUrl';
import type { EngineProfile, UserProfileEntry } from '../types';

interface ProfileChooserPageProps {
  onReady: () => void;
}

export function ProfileChooserPage({ onReady }: ProfileChooserPageProps) {
  const {
    engineProfiles,
    selectEngineProfile,
    selectUserProfile,
    createEngineProfile,
    loadGames,
  } = useLibraryStore();
  const gamepad = useGamepad();

  const [phase, setPhase] = useState<'engine' | 'user'>('engine');
  const [focusedIdx, setFocusedIdx] = useState(0);
  const [users, setUsers] = useState<UserProfileEntry[]>([]);
  const [selectedEngine, setSelectedEngine] = useState<EngineProfile | null>(null);
  const [showCreateEngine, setShowCreateEngine] = useState(false);
  const [newName, setNewName] = useState('');
  const [newSubtitle, setNewSubtitle] = useState('');

  const items = phase === 'engine' ? engineProfiles : users;
  const maxIdx = items.length - 1 + (phase === 'engine' ? 1 : 0);

  const handleSelectEngine = async (ep: EngineProfile) => {
    setSelectedEngine(ep);
    await selectEngineProfile(ep.id);
    const store = useLibraryStore.getState();
    const userList = store.userProfiles;
    if (userList.length <= 1) {
      const defaultUser = userList[0];
      if (defaultUser) {
        await selectUserProfile(defaultUser.id);
      }
      await loadGames();
      onReady();
    } else {
      setUsers(userList);
      setPhase('user');
      setFocusedIdx(0);
    }
  };

  const handleSelectUser = async (user: UserProfileEntry) => {
    await selectUserProfile(user.id);
    await loadGames();
    onReady();
  };

  const handleCreateEngine = async () => {
    if (!newName.trim()) return;
    await createEngineProfile({
      name: newName.trim(),
      subtitle: newSubtitle.trim() || undefined,
    });
    setShowCreateEngine(false);
    setNewName('');
    setNewSubtitle('');
  };

  const handleAction = useCallback(
    (action: string) => {
      if (showCreateEngine) {
        if (action === 'back') setShowCreateEngine(false);
        return;
      }

      switch (action) {
        case 'left':
          setFocusedIdx((i) => Math.max(0, i - 1));
          break;
        case 'right':
          setFocusedIdx((i) => Math.min(maxIdx, i + 1));
          break;
        case 'confirm':
          if (phase === 'engine') {
            if (focusedIdx === engineProfiles.length) {
              setShowCreateEngine(true);
            } else {
              handleSelectEngine(engineProfiles[focusedIdx]);
            }
          } else {
            handleSelectUser(users[focusedIdx]);
          }
          break;
        case 'back':
          if (phase === 'user') {
            setPhase('engine');
            setFocusedIdx(0);
          }
          break;
      }
    },
    [phase, focusedIdx, maxIdx, engineProfiles, users, showCreateEngine],
  );

  useController({ onAction: handleAction });

  return (
    <div className="fixed inset-0 bg-black flex flex-col items-center justify-center overflow-auto">
      {/* Ambient glow */}
      <div
        className="absolute inset-0 pointer-events-none"
        style={{
          background:
            'radial-gradient(ellipse at center, rgba(214, 152, 28, 0.12) 0%, rgba(0,0,0,0) 70%)',
        }}
      />

      <div className="relative z-10 flex flex-col items-center w-full max-w-6xl px-12">
        <h1 className="font-display-sans text-white text-4xl tracking-[0.3em] mb-2">
          XANDSTATION
        </h1>
        <p className="text-zinc-400 text-sm mb-12">
          {phase === 'engine'
            ? 'Select a profile'
            : `Select user for ${selectedEngine?.name ?? ''}`}
        </p>

        {/* Cards row */}
        <div className="flex items-center justify-center gap-6 overflow-visible pb-4 px-8">
          {phase === 'engine' &&
            engineProfiles.map((ep, idx) => (
              <button
                key={ep.id}
                onClick={() => handleSelectEngine(ep)}
                className={[
                  'flex flex-col items-center gap-4 px-8 py-8 rounded-2xl border transition-all min-w-[200px]',
                  idx === focusedIdx
                    ? 'border-amber-400/60 bg-white/5 scale-105 shadow-[0_0_40px_rgba(214,152,28,0.2)]'
                    : 'border-white/10 bg-white/[0.02] hover:bg-white/5',
                ].join(' ')}
              >
                <div className="w-16 h-16 rounded-full bg-gradient-to-br from-violet-500 to-amber-500 flex items-center justify-center text-white text-2xl font-bold shadow-lg">
                  {ep.name.charAt(0).toUpperCase()}
                </div>
                <div className="text-center">
                  <div className="text-white font-semibold text-base">{ep.name}</div>
                  {ep.subtitle && (
                    <div className="text-zinc-400 text-xs mt-1 italic">{ep.subtitle}</div>
                  )}
                </div>
              </button>
            ))}

          {phase === 'engine' && (
            <button
              onClick={() => setShowCreateEngine(true)}
              className={[
                'flex flex-col items-center justify-center gap-3 px-8 py-8 rounded-2xl border border-dashed transition-all min-w-[200px] min-h-[180px]',
                focusedIdx === engineProfiles.length
                  ? 'border-amber-400/60 bg-white/5'
                  : 'border-zinc-700 hover:border-zinc-500 hover:bg-white/[0.02]',
              ].join(' ')}
            >
              <Plus size={28} className="text-zinc-500" />
              <span className="text-zinc-500 text-sm font-medium">New Profile</span>
            </button>
          )}

          {phase === 'user' &&
            users.map((user, idx) => (
              <button
                key={user.id}
                onClick={() => handleSelectUser(user)}
                className={[
                  'flex flex-col items-center gap-4 px-8 py-8 rounded-2xl border transition-all min-w-[180px]',
                  idx === focusedIdx
                    ? 'border-amber-400/60 bg-white/5 scale-105 shadow-[0_0_40px_rgba(214,152,28,0.2)]'
                    : 'border-white/10 bg-white/[0.02] hover:bg-white/5',
                ].join(' ')}
              >
                <div className="w-16 h-16 rounded-full overflow-hidden bg-gradient-to-br from-amber-400 to-amber-600 flex items-center justify-center shadow-lg">
                  {user.avatar_path ? (
                    <img
                      src={assetUrl(user.avatar_path)}
                      alt={user.name}
                      className="w-full h-full object-cover"
                      draggable={false}
                    />
                  ) : (
                    <User size={28} className="text-amber-950" />
                  )}
                </div>
                <div className="text-center">
                  <div className="text-white font-medium text-sm">{user.name}</div>
                  {user.is_default && (
                    <div className="text-amber-400/70 text-[10px] mt-1 uppercase tracking-widest">
                      Default
                    </div>
                  )}
                </div>
              </button>
            ))}
        </div>

        {/* Hint */}
        <p className="mt-8 text-xs text-zinc-500">
          {gamepad.kind === 'keyboard'
            ? 'Arrow keys to navigate \u00b7 Enter to select \u00b7 Esc to go back'
            : 'D-pad to navigate \u00b7 Cross to select \u00b7 Circle to go back'}
        </p>
      </div>

      {/* Create engine profile modal */}
      {showCreateEngine && (
        <div className="absolute inset-0 z-50 bg-black/80 backdrop-blur-md flex items-center justify-center">
          <div className="w-full max-w-md bg-zinc-950/95 border border-white/10 rounded-3xl shadow-2xl p-6">
            <h2 className="text-lg font-semibold text-white mb-4">New Engine Profile</h2>
            <div className="space-y-4">
              <div>
                <label className="block text-[11px] font-semibold tracking-wider text-zinc-400 uppercase mb-2">
                  Profile Name
                </label>
                <input
                  type="text"
                  value={newName}
                  onChange={(e) => setNewName(e.target.value)}
                  placeholder="XandStation Classics"
                  maxLength={48}
                  autoFocus
                  className="w-full px-4 py-3 bg-zinc-900 border border-white/10 rounded-xl text-white placeholder-zinc-500 focus:outline-none focus:border-violet-400/60"
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') handleCreateEngine();
                    if (e.key === 'Escape') setShowCreateEngine(false);
                  }}
                />
              </div>
              <div>
                <label className="block text-[11px] font-semibold tracking-wider text-zinc-400 uppercase mb-2">
                  Subtitle (optional)
                </label>
                <input
                  type="text"
                  value={newSubtitle}
                  onChange={(e) => setNewSubtitle(e.target.value)}
                  placeholder="Classics"
                  maxLength={32}
                  className="w-full px-4 py-3 bg-zinc-900 border border-white/10 rounded-xl text-white placeholder-zinc-500 focus:outline-none focus:border-violet-400/60"
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') handleCreateEngine();
                    if (e.key === 'Escape') setShowCreateEngine(false);
                  }}
                />
              </div>
            </div>
            <div className="flex justify-end gap-3 mt-6">
              <button
                onClick={() => setShowCreateEngine(false)}
                className="px-4 py-2 rounded-xl text-zinc-300 hover:bg-white/5 text-sm"
              >
                Cancel
              </button>
              <button
                onClick={handleCreateEngine}
                disabled={!newName.trim()}
                className="px-5 py-2 rounded-xl bg-violet-600 hover:bg-violet-500 text-white text-sm font-semibold shadow-lg disabled:opacity-60"
              >
                Create
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

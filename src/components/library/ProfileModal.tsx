import { useEffect, useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { X, ImagePlus, User, Trash2 } from 'lucide-react';
import { useLibraryStore } from '../../store';
import { assetUrl } from '../../utils/assetUrl';

interface ProfileModalProps {
  open: boolean;
  onClose: () => void;
}

/**
 * Modal for editing the user's display name and avatar. The avatar is
 * uploaded by picking a local image file via Tauri's native dialog —
 * the backend then copies the chosen file into the app's profile
 * directory so it's owned by us and survives the original file moving
 * or being deleted.
 */
export function ProfileModal({ open, onClose }: ProfileModalProps) {
  const { profile, updateProfile } = useLibraryStore();

  const [name, setName] = useState('');
  const [avatarSourcePath, setAvatarSourcePath] = useState<string | null>(null);
  const [clearAvatar, setClearAvatar] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Reset form whenever the modal is opened so it always reflects the
  // latest persisted profile rather than stale local state.
  useEffect(() => {
    if (!open) return;
    setName(profile?.name ?? '');
    setAvatarSourcePath(null);
    setClearAvatar(false);
    setError(null);
  }, [open, profile]);

  if (!open) return null;

  // Visual preview: the freshly-picked source path takes precedence,
  // then the saved avatar (unless the user just hit Remove).
  const previewSrc = avatarSourcePath
    ? assetUrl(avatarSourcePath)
    : !clearAvatar
      ? assetUrl(profile?.avatar_path)
      : undefined;

  const handlePickAvatar = async () => {
    try {
      const selected = await openDialog({
        multiple: false,
        filters: [
          {
            name: 'Image',
            extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp'],
          },
        ],
      });
      if (typeof selected === 'string') {
        setAvatarSourcePath(selected);
        setClearAvatar(false);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const handleRemoveAvatar = () => {
    setAvatarSourcePath(null);
    setClearAvatar(true);
  };

  const handleSave = async () => {
    setSaving(true);
    setError(null);
    try {
      await updateProfile({
        name: name.trim(),
        avatar_source_path: clearAvatar ? '' : (avatarSourcePath ?? undefined),
      });
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="absolute inset-0 z-[70] bg-black/80 backdrop-blur-md flex items-center justify-center p-8">
      <div className="w-full max-w-lg bg-zinc-950/95 border border-white/10 rounded-3xl shadow-2xl overflow-hidden">
        <div className="flex items-center justify-between px-6 pt-5 pb-4 border-b border-white/5">
          <div>
            <div className="text-[10px] font-bold tracking-[0.3em] text-zinc-400 uppercase">
              Profile
            </div>
            <h2 className="text-xl font-semibold text-white mt-1">Edit your profile</h2>
          </div>
          <button
            onClick={onClose}
            className="p-2 rounded-lg text-zinc-400 hover:text-white hover:bg-white/5"
            aria-label="Close"
          >
            <X size={18} />
          </button>
        </div>

        <div className="px-6 py-6 space-y-6">
          {/* Avatar preview + actions */}
          <div className="flex items-center gap-5">
            <div className="relative w-20 h-20 rounded-full overflow-hidden border border-white/10 bg-gradient-to-br from-amber-400 to-amber-600 shadow-lg flex items-center justify-center">
              {previewSrc ? (
                <img
                  src={previewSrc}
                  alt="Avatar preview"
                  className="w-full h-full object-cover"
                  draggable={false}
                />
              ) : (
                <User size={32} className="text-amber-950" />
              )}
            </div>
            <div className="flex flex-col gap-2">
              <button
                onClick={handlePickAvatar}
                className="inline-flex items-center gap-2 bg-white text-zinc-900 px-4 py-2 rounded-xl text-sm font-semibold hover:bg-zinc-200"
              >
                <ImagePlus size={16} />
                {profile?.avatar_path || avatarSourcePath ? 'Change picture' : 'Upload picture'}
              </button>
              {(profile?.avatar_path || avatarSourcePath) && !clearAvatar && (
                <button
                  onClick={handleRemoveAvatar}
                  className="inline-flex items-center gap-2 text-zinc-400 hover:text-red-400 px-1 text-xs"
                >
                  <Trash2 size={13} />
                  Remove picture
                </button>
              )}
            </div>
          </div>

          {/* Name field */}
          <div>
            <label
              htmlFor="profile-name"
              className="block text-[11px] font-semibold tracking-wider text-zinc-400 uppercase mb-2"
            >
              Display name
            </label>
            <input
              id="profile-name"
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Player One"
              maxLength={48}
              className="w-full px-4 py-3 bg-zinc-900 border border-white/10 rounded-xl text-white placeholder-zinc-500 focus:outline-none focus:border-violet-400/60"
            />
          </div>

          {error && (
            <div className="text-sm text-red-300 bg-red-900/30 border border-red-700/50 rounded-lg px-3 py-2">
              {error}
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-3 px-6 py-4 bg-black/40 border-t border-white/5">
          <button
            onClick={onClose}
            disabled={saving}
            className="px-4 py-2 rounded-xl text-zinc-300 hover:bg-white/5 text-sm font-medium disabled:opacity-50"
          >
            Cancel
          </button>
          <button
            onClick={handleSave}
            disabled={saving}
            className="px-5 py-2 rounded-xl bg-violet-600 hover:bg-violet-500 text-white text-sm font-semibold shadow-lg disabled:opacity-60"
          >
            {saving ? 'Saving…' : 'Save changes'}
          </button>
        </div>
      </div>
    </div>
  );
}

import { useEffect, useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { ChevronRight, ImagePlus, User, Sparkles } from 'lucide-react';
import { useLibraryStore } from '../../store';
import { assetUrl } from '../../utils/assetUrl';

interface OnboardingModalProps {
  /** Called once the user finishes (or skips) the flow. The store's
   *  `profile.onboarded` flag has already been set to true by the time
   *  this fires. */
  onFinished: () => void;
}

type Step = 'welcome' | 'name' | 'avatar' | 'finish';

/**
 * Friendly first-launch onboarding shown right after the splash screen
 * when the user hasn't set up their profile yet. Walks the user
 * through:
 *
 *  1. Welcome (single click to start, single click to skip).
 *  2. Display name (required to advance, but a default is offered).
 *  3. Profile picture (entirely optional, with a clear "Skip" button).
 *  4. Finish — saves everything in one update + flips the onboarded
 *     flag so the modal never appears again.
 *
 * Keyboard / controller friendly: Enter advances, Esc skips the step.
 * The modal is purposely opaque (full-screen) so the user can't reach
 * the library underneath until they've finished or skipped.
 */
export function OnboardingModal({ onFinished }: OnboardingModalProps) {
  const { updateProfile } = useLibraryStore();

  const [step, setStep] = useState<Step>('welcome');
  const [name, setName] = useState('');
  const [avatarSourcePath, setAvatarSourcePath] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Esc skips on every step — the user is never trapped.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        finish({ skipName: !name.trim(), skipAvatar: !avatarSourcePath });
      }
      if (e.key === 'Enter') {
        e.preventDefault();
        advance();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [step, name, avatarSourcePath]);

  const advance = () => {
    setError(null);
    if (step === 'welcome') return setStep('name');
    if (step === 'name') return setStep('avatar');
    if (step === 'avatar') return finish({ skipName: false, skipAvatar: !avatarSourcePath });
  };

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
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  /**
   * Persist whatever the user has filled in so far and dismiss. We
   * always set `mark_onboarded: true` here so the user is never asked
   * again, even if they skipped the avatar / name steps — they can
   * always edit their profile later from the Top Menu.
   */
  const finish = async ({
    skipName,
    skipAvatar,
  }: {
    skipName: boolean;
    skipAvatar: boolean;
  }) => {
    if (saving) return;
    setSaving(true);
    setError(null);
    try {
      await updateProfile({
        name: skipName ? '' : name.trim(),
        avatar_source_path: skipAvatar ? undefined : (avatarSourcePath ?? undefined),
        mark_onboarded: true,
      });
      onFinished();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-[80] bg-black flex items-center justify-center overflow-hidden">
      {/* Soft ambient gradient */}
      <div className="absolute inset-0 bg-[radial-gradient(circle_at_30%_20%,rgba(124,58,237,0.18),transparent_55%)]" />
      <div className="absolute inset-0 bg-[radial-gradient(circle_at_75%_85%,rgba(244,114,182,0.12),transparent_60%)]" />

      <div className="relative z-10 w-full max-w-xl mx-8 p-10 rounded-3xl bg-zinc-950/80 border border-white/10 shadow-2xl backdrop-blur-xl">
        {step === 'welcome' && (
          <WelcomeStep
            onContinue={advance}
            onSkip={() => finish({ skipName: true, skipAvatar: true })}
          />
        )}

        {step === 'name' && (
          <NameStep
            name={name}
            setName={setName}
            onContinue={advance}
            onSkip={() => {
              setName('');
              setStep('avatar');
            }}
          />
        )}

        {step === 'avatar' && (
          <AvatarStep
            avatarSourcePath={avatarSourcePath}
            onPick={handlePickAvatar}
            onContinue={() => finish({ skipName: !name.trim(), skipAvatar: !avatarSourcePath })}
            onSkip={() => finish({ skipName: !name.trim(), skipAvatar: true })}
            saving={saving}
          />
        )}

        {error && (
          <div className="mt-5 text-sm text-red-300 bg-red-900/30 border border-red-700/50 rounded-lg px-3 py-2">
            {error}
          </div>
        )}

        <p className="mt-6 text-center text-[11px] text-zinc-500">
          You can change any of this later from the top menu.
        </p>
      </div>
    </div>
  );
}

// ---------- Steps ----------

function WelcomeStep({
  onContinue,
  onSkip,
}: {
  onContinue: () => void;
  onSkip: () => void;
}) {
  return (
    <div className="text-center">
      <div className="inline-flex items-center justify-center w-16 h-16 rounded-2xl bg-gradient-to-br from-amber-400 to-amber-600 text-amber-950 shadow-lg mb-5">
        <Sparkles size={28} />
      </div>
      <h1 className="font-display-sans text-white text-3xl font-bold tracking-tight">
        Welcome to Xandstation
      </h1>
      <p className="mt-3 text-zinc-300 leading-relaxed">
        Let's set up your profile so the library feels like yours. It only takes
        a moment — name and a picture, that's it.
      </p>

      <div className="flex flex-col items-center gap-2 mt-8">
        <button
          onClick={onContinue}
          className="inline-flex items-center gap-2 bg-white text-zinc-900 px-7 py-3 rounded-xl text-base font-semibold hover:bg-zinc-200 shadow-lg"
        >
          Get started <ChevronRight size={16} />
        </button>
        <button
          onClick={onSkip}
          className="text-xs text-zinc-500 hover:text-zinc-300 mt-1"
        >
          Skip for now
        </button>
      </div>
    </div>
  );
}

function NameStep({
  name,
  setName,
  onContinue,
  onSkip,
}: {
  name: string;
  setName: (s: string) => void;
  onContinue: () => void;
  onSkip: () => void;
}) {
  return (
    <div>
      <h2 className="font-display-sans text-white text-2xl font-bold tracking-tight">
        What should we call you?
      </h2>
      <p className="mt-2 text-zinc-400 text-sm">
        Your display name shows up in the top bar and on the Now Playing screen.
      </p>

      <input
        autoFocus
        type="text"
        value={name}
        onChange={(e) => setName(e.target.value)}
        placeholder="Player One"
        maxLength={48}
        className="mt-6 w-full px-5 py-4 bg-zinc-900 border border-white/10 rounded-2xl text-lg text-white placeholder-zinc-600 focus:outline-none focus:border-violet-400/60"
      />

      <div className="flex items-center justify-end gap-3 mt-6">
        <button
          onClick={onSkip}
          className="px-4 py-2 text-sm text-zinc-400 hover:text-white"
        >
          Skip
        </button>
        <button
          onClick={onContinue}
          className="inline-flex items-center gap-2 bg-violet-600 hover:bg-violet-500 text-white px-6 py-2.5 rounded-xl text-sm font-semibold shadow-lg"
        >
          Next <ChevronRight size={16} />
        </button>
      </div>
    </div>
  );
}

function AvatarStep({
  avatarSourcePath,
  onPick,
  onContinue,
  onSkip,
  saving,
}: {
  avatarSourcePath: string | null;
  onPick: () => void;
  onContinue: () => void;
  onSkip: () => void;
  saving: boolean;
}) {
  const previewSrc = assetUrl(avatarSourcePath ?? undefined);
  return (
    <div>
      <h2 className="font-display-sans text-white text-2xl font-bold tracking-tight">
        Pick a profile picture
      </h2>
      <p className="mt-2 text-zinc-400 text-sm">
        Optional — purely cosmetic. PNG, JPG, WebP, or GIF.
      </p>

      <div className="flex items-center gap-6 mt-6">
        <div className="w-24 h-24 rounded-full overflow-hidden border border-white/10 bg-gradient-to-br from-amber-400 to-amber-600 shadow-lg flex items-center justify-center shrink-0">
          {previewSrc ? (
            <img src={previewSrc} alt="Avatar preview" className="w-full h-full object-cover" />
          ) : (
            <User size={36} className="text-amber-950" />
          )}
        </div>
        <button
          onClick={onPick}
          className="inline-flex items-center gap-2 bg-white text-zinc-900 px-5 py-2.5 rounded-xl text-sm font-semibold hover:bg-zinc-200 shadow"
        >
          <ImagePlus size={16} />
          {avatarSourcePath ? 'Pick a different one' : 'Upload picture'}
        </button>
      </div>

      <div className="flex items-center justify-end gap-3 mt-8">
        <button
          onClick={onSkip}
          disabled={saving}
          className="px-4 py-2 text-sm text-zinc-400 hover:text-white disabled:opacity-50"
        >
          Skip
        </button>
        <button
          onClick={onContinue}
          disabled={saving}
          className="inline-flex items-center gap-2 bg-violet-600 hover:bg-violet-500 text-white px-6 py-2.5 rounded-xl text-sm font-semibold shadow-lg disabled:opacity-60"
        >
          {saving ? 'Saving…' : 'Finish'}
        </button>
      </div>
    </div>
  );
}

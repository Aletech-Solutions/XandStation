import { useEffect, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { listen } from '@tauri-apps/api/event';
import { useLibraryStore } from './store';
import { LibraryPage } from './pages/LibraryPage';
import { BigPicturePage } from './pages/BigPicturePage';
import { BigPictureSwitchin } from './pages/BigPictureSwitchin';
import { ProfileChooserPage } from './pages/ProfileChooserPage';
import { SplashScreen } from './components/splash/SplashScreen';
import { OnboardingModal } from './components/onboarding/OnboardingModal';
import { applyTheme, loadTheme } from './hooks/useTheme';
import { quitApp } from './lib/quitApp';
import { api } from './api';
import { LaunchInputToast } from './components/controller/InputDevice';
import { DiagnosticsPanel } from './components/controller/DiagnosticsPanel';
import { PlayWithModal } from './components/controller/PlayWithModal';

const SPLASH_KEY = 'xandstation:splash_seen';

function getActiveEngineSubtitle(): string | undefined {
  const state = useLibraryStore.getState();
  const ep = state.engineProfiles.find((p) => p.id === state.activeEngineProfileId);
  return ep?.subtitle || ep?.name;
}

/**
 * When the launch splash ends, XandStation still owns the foreground. Hand it
 * to the game's window, retrying for a few seconds because emulators can open
 * (or switch to fullscreen) a little after the splash. Without this the
 * emulator stays behind and the user only sees the Now Playing screen.
 */
function handOffToGame() {
  const delays = [0, 400, 1200, 2500, 5000];
  let i = 0;
  const attempt = () => {
    const gameId = useLibraryStore.getState().runningGameId;
    if (!gameId) return;
    api.launch
      .focus(gameId)
      .then((inFront) => {
        if (!inFront && ++i < delays.length) setTimeout(attempt, delays[i] - delays[i - 1]);
      })
      .catch(() => undefined);
  };
  attempt();
}

export default function App() {
  const { appMode, initEvents, profile, loadProfile, loadEngineProfiles, loadGames, showLaunchSplash } = useLibraryStore();

  useEffect(() => {
    const win = getCurrentWindow();
    (async () => {
      try {
        await win.setDecorations(false);
        await win.setFullscreen(true);
        await win.show();
        await win.setFocus();
      } catch (err) {
        console.error('Failed to enter fullscreen on launch', err);
        win.show().catch(() => undefined);
      }
    })();
  }, []);

  // Boot phase:
  //   'brand-splash'   → 1st splash: "XANDSTATION" only
  //   'choosing'       → profile chooser (skipped when ≤1 profiles)
  //   'engine-splash'  → 2nd splash: "XANDSTATION" + engine name
  //   'ready'          → main library
  const [bootPhase, setBootPhase] = useState<
    'brand-splash' | 'choosing' | 'engine-splash' | 'ready'
  >(() => {
    try {
      return sessionStorage.getItem(SPLASH_KEY) !== '1' ? 'brand-splash' : 'choosing';
    } catch {
      return 'brand-splash';
    }
  });

  const [engineSplashSubtitle, setEngineSplashSubtitle] = useState<string | undefined>();
  const [bpTemplate, setBpTemplate] = useState<string>('default');

  useEffect(() => {
    api.rawSetting
      .get('bp_template')
      .then((v: string | null) => setBpTemplate(v || 'default'))
      .catch(console.error);

    const onTemplateChange = ((e: CustomEvent<string>) => {
      setBpTemplate(e.detail || 'default');
    }) as EventListener;
    window.addEventListener('bp-template-changed', onTemplateChange);
    return () => window.removeEventListener('bp-template-changed', onTemplateChange);
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    initEvents().then((fn) => { unlisten = fn; });
    return () => { unlisten?.(); };
  }, [initEvents]);

  useEffect(() => {
    loadProfile().catch((e) => console.error('Failed to load profile', e));
  }, [loadProfile]);

  // Graceful quit: Start+Circle (gamepad) or Ctrl+F11 (keyboard).
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen<void>('quit-app', () => {
      quitApp().catch((e) => console.error('Failed to quit', e));
    }).then((fn) => { unlisten = fn; });
    return () => { unlisten?.(); };
  }, []);

  useEffect(() => {
    loadTheme().then(applyTheme).catch((e) => console.error('Failed to load theme', e));
  }, []);

  // After brand splash finishes → load profiles and decide chooser or auto-select
  const handleBrandSplashFinished = () => {
    try { sessionStorage.setItem(SPLASH_KEY, '1'); } catch { /* ok */ }
    loadEngineProfiles()
      .then(() => {
        const state = useLibraryStore.getState();
        if (state.profileReady) {
          setEngineSplashSubtitle(getActiveEngineSubtitle());
          setBootPhase('engine-splash');
        } else if (state.engineProfiles.length === 0) {
          setBootPhase('ready');
        } else if (state.engineProfiles.length === 1) {
          setEngineSplashSubtitle(state.engineProfiles[0].subtitle || state.engineProfiles[0].name);
          setBootPhase('engine-splash');
        } else {
          setBootPhase('choosing');
        }
      })
      .catch((e) => {
        console.error('Failed to load engine profiles', e);
        setBootPhase('ready');
      });
  };

  // When boot starts at 'choosing' (splash already seen), load profiles
  useEffect(() => {
    if (bootPhase !== 'choosing') return;
    loadEngineProfiles()
      .then(() => {
        const state = useLibraryStore.getState();
        if (state.profileReady) {
          setEngineSplashSubtitle(getActiveEngineSubtitle());
          setBootPhase('engine-splash');
        } else if (state.engineProfiles.length === 0) {
          setBootPhase('ready');
        }
        // else stay on 'choosing' to show ProfileChooserPage
      })
      .catch((e) => {
        console.error('Failed to load engine profiles', e);
        setBootPhase('ready');
      });
  }, [bootPhase, loadEngineProfiles]);

  // After profile is chosen → show engine splash
  const handleProfileChosen = () => {
    setEngineSplashSubtitle(getActiveEngineSubtitle());
    setBootPhase('engine-splash');
  };

  // After engine splash finishes → load games and enter library
  const handleEngineSplashFinished = () => {
    setBootPhase('ready');
  };

  useEffect(() => {
    if (bootPhase !== 'ready') return;
    loadGames().catch((e) => console.error('Failed to load games', e));
  }, [bootPhase, loadGames]);

  const showOnboarding = bootPhase === 'ready' && profile !== undefined && !profile.onboarded;

  // While the launch splash is up, force alwaysOnTop so the
  // briefly-windowed game underneath stays hidden.
  useEffect(() => {
    if (!showLaunchSplash) return;
    const win = getCurrentWindow();
    win.setAlwaysOnTop(true).catch((e) =>
      console.error('Failed to enable alwaysOnTop for launch splash', e)
    );
    return () => {
      win
        .setAlwaysOnTop(false)
        .catch((e) => console.error('Failed to disable alwaysOnTop after launch splash', e))
        .finally(() => handOffToGame());
    };
  }, [showLaunchSplash]);

  return (
    <>
      {bootPhase === 'choosing' && (
        <ProfileChooserPage onReady={handleProfileChosen} />
      )}
      {bootPhase === 'ready' && (
        appMode === 'bigpicture'
          ? (bpTemplate === 'switchin' ? <BigPictureSwitchin /> : <BigPicturePage />)
          : <LibraryPage />
      )}

      {/* 1st splash — brand only, no subtitle */}
      {bootPhase === 'brand-splash' && (
        <SplashScreen
          title="XANDSTATION"
          subtitle=""
          onFinished={handleBrandSplashFinished}
        />
      )}

      {/* 2nd splash — brand + engine name */}
      {bootPhase === 'engine-splash' && (
        <SplashScreen
          title="XANDSTATION"
          subtitle={engineSplashSubtitle}
          onFinished={handleEngineSplashFinished}
        />
      )}

      {/* 3rd splash — game launch, brand + engine name */}
      {showLaunchSplash && (
        <SplashScreen
          duration={15000}
          skippable={false}
          title="XANDSTATION"
          subtitle={getActiveEngineSubtitle()}
          onFinished={() => undefined}
        />
      )}

      {showOnboarding && <OnboardingModal onFinished={() => undefined} />}

      {/* What the controller layer did on the last launch */}
      <LaunchInputToast />
      {/* Controller diagnostics (Ctrl+Shift+D) */}
      <DiagnosticsPanel />
      {/* "Play with…" controller picker, opened by every Play button */}
      <PlayWithModal />
    </>
  );
}

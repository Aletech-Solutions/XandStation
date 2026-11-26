import { create } from 'zustand';
import { api } from '../api';
import type { ControllerSettings, ControllerSettingsPatch, InputDevice } from '../types';

/** What the controller layer did on the last launch (shown as a toast). */
export interface LaunchInputInfo {
  gameId: string;
  summary: string;
  notes: string[];
  /** Emulator settings XandStation changed for this launch. */
  setup?: string[];
  at: number;
}

interface InputState {
  /** Saved controller settings for the active profile (null until loaded). */
  settings: ControllerSettings | null;
  /** Bumped on every change so plan previews refetch. */
  revision: number;
  lastLaunch: LaunchInputInfo | null;
  /** Controller diagnostics panel open. */
  diagOpen: boolean;
  setDiagOpen: (open: boolean) => void;
  /** Game waiting in the "Play with…" modal (null = closed). */
  playPrompt: string | null;
  setPlayPrompt: (gameId: string | null) => void;

  load: () => Promise<void>;
  setDevice: (device: InputDevice) => Promise<void>;
  patch: (patch: ControllerSettingsPatch) => Promise<void>;
  /** Re-fetch plan previews without changing settings (pads plugged/unplugged). */
  touch: () => void;
  setLastLaunch: (info: LaunchInputInfo | null) => void;
}

export const useInputStore = create<InputState>((set, get) => ({
  settings: null,
  revision: 0,
  lastLaunch: null,
  diagOpen: false,
  setDiagOpen: (diagOpen) => set({ diagOpen }),
  playPrompt: null,
  setPlayPrompt: (playPrompt) => set({ playPrompt }),

  load: async () => {
    try {
      const settings = await api.controllers.getSettings();
      set({ settings, revision: get().revision + 1 });
    } catch (e) {
      console.error('[input] load settings failed', e);
    }
  },

  setDevice: async (device) => get().patch({ input_device: device }),

  patch: async (patch) => {
    // Optimistic so the picker responds instantly, then reconcile.
    const prev = get().settings;
    if (prev) set({ settings: { ...prev, ...patch } as ControllerSettings });
    try {
      const settings = await api.controllers.updateSettings(patch);
      set({ settings, revision: get().revision + 1 });
    } catch (e) {
      console.error('[input] update settings failed', e);
      set({ settings: prev });
    }
  },

  touch: () => set({ revision: get().revision + 1 }),

  setLastLaunch: (lastLaunch) => set({ lastLaunch }),
}));

export const INPUT_DEVICE_ORDER: InputDevice[] = ['keyboard', 'xbox', 'playstation', 'auto'];

export const INPUT_DEVICE_LABEL: Record<InputDevice, string> = {
  keyboard: 'Keyboard & mouse',
  xbox: 'Xbox controller',
  playstation: 'PlayStation controller',
  auto: 'Auto-detect',
};

export const INPUT_DEVICE_SHORT: Record<InputDevice, string> = {
  keyboard: 'Keyboard',
  xbox: 'Xbox',
  playstation: 'PlayStation',
  auto: 'Auto',
};

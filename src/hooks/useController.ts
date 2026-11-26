import { useEffect, useRef, useCallback, useState } from 'react';

export type ControllerAction =
  | 'up'
  | 'down'
  | 'left'
  | 'right'
  | 'confirm'      // Cross / Enter
  | 'back'         // Circle / Escape
  | 'details'      // Square / I
  | 'topMenu'      // Triangle / T
  | 'prevTab'      // L1 / Shift+Tab
  | 'nextTab'      // R1 / Tab
  | 'options'      // Share / Touchpad press
  | 'start';       // Options button / "/"

interface ControllerOptions {
  onAction: (action: ControllerAction) => void;
  enabled?: boolean;
  /** A modal's handler: keeps working while a modal holds the lock. */
  modal?: boolean;
}

// While a modal (e.g. the Play controller picker) is open, page-level
// handlers stop receiving actions so A/Enter doesn't also launch or navigate
// behind it.
let modalLocks = 0;

/** Hold the controller lock while `active` is true. */
export function useControllerLock(active: boolean) {
  useEffect(() => {
    if (!active) return;
    modalLocks += 1;
    return () => {
      modalLocks -= 1;
    };
  }, [active]);
}

// Standard Gamepad API mapping (DS4/DS5/Xbox all share this layout when in
// "standard" gamepad mode). Index → semantic action.
const STANDARD_BUTTONS: Record<number, ControllerAction> = {
  0: 'confirm',  // Cross  / A
  1: 'back',     // Circle / B
  2: 'details',  // Square / X
  3: 'topMenu',  // Triangle / Y
  4: 'prevTab',  // L1 / LB
  5: 'nextTab',  // R1 / RB
  8: 'options',  // Share / Back
  9: 'start',    // Options / Start
  12: 'up',
  13: 'down',
  14: 'left',
  15: 'right',
};

const AXIS_DEAD_ZONE = 0.4;
const REPEAT_DELAY = 150; // ms between repeated axis actions

/**
 * Listens to keyboard and the first connected Gamepad and dispatches
 * semantic `ControllerAction`s. Designed to work with PlayStation, Xbox
 * and other XInput-compatible controllers in the browser's "standard"
 * gamepad mapping.
 */
export function useController({ onAction, enabled = true, modal = false }: ControllerOptions) {
  const lastAxisAction = useRef<{ action: ControllerAction; time: number } | null>(null);
  const prevButtons = useRef<boolean[]>([]);
  const rafId = useRef<number>(0);
  // Hold the latest onAction so we can poll without re-binding RAF each render.
  const onActionRef = useRef(onAction);
  const modalRef = useRef(modal);
  modalRef.current = modal;
  const blocked = () => modalLocks > 0 && !modalRef.current;
  onActionRef.current = (a: ControllerAction) => {
    if (!blocked()) onAction(a);
  };

  const handleKeyboard = useCallback(
    (e: KeyboardEvent) => {
      if (!enabled || blocked()) return;
      // Don't hijack typing in inputs/textareas.
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA') return;

      let action: ControllerAction | null = null;
      switch (e.key) {
        case 'ArrowUp':    action = 'up';      break;
        case 'ArrowDown':  action = 'down';    break;
        case 'ArrowLeft':  action = 'left';    break;
        case 'ArrowRight': action = 'right';   break;
        case 'Enter':
        case ' ':          action = 'confirm'; break;
        case 'Escape':     action = 'back';    break;
        case 'i':
        case 'I':          action = 'details'; break;
        case 't':
        case 'T':          action = 'topMenu'; break;
        case 'Tab':        action = e.shiftKey ? 'prevTab' : 'nextTab'; break;
        case '/':          action = 'start';   break;
        // F10 mirrors the controller's Share/Touchpad button → Exit Big
        // Picture back to desktop. Discoverable shortcut when no
        // controller is plugged in.
        case 'F10':        action = 'options'; break;
      }
      if (action) {
        e.preventDefault();
        onActionRef.current(action);
      }
    },
    [enabled]
  );

  useEffect(() => {
    window.addEventListener('keydown', handleKeyboard);
    return () => window.removeEventListener('keydown', handleKeyboard);
  }, [handleKeyboard]);

  useEffect(() => {
    if (!enabled) return;

    const poll = () => {
      const gamepads = navigator.getGamepads();
      const gp = gamepads.find((g) => g !== null);
      if (gp) {
        gp.buttons.forEach((btn, idx) => {
          const action = STANDARD_BUTTONS[idx];
          if (!action) return;
          const wasPressed = prevButtons.current[idx] ?? false;
          if (btn.pressed && !wasPressed) {
            onActionRef.current(action);
          }
          prevButtons.current[idx] = btn.pressed;
        });

        // Left stick → directional repeats.
        const lx = gp.axes[0] ?? 0;
        const ly = gp.axes[1] ?? 0;
        let axisAction: ControllerAction | null = null;
        if (Math.abs(ly) > AXIS_DEAD_ZONE) {
          axisAction = ly < 0 ? 'up' : 'down';
        } else if (Math.abs(lx) > AXIS_DEAD_ZONE) {
          axisAction = lx < 0 ? 'left' : 'right';
        }

        const now = Date.now();
        if (axisAction) {
          const last = lastAxisAction.current;
          if (!last || last.action !== axisAction || now - last.time > REPEAT_DELAY) {
            onActionRef.current(axisAction);
            lastAxisAction.current = { action: axisAction, time: now };
          }
        } else {
          lastAxisAction.current = null;
        }
      }

      rafId.current = requestAnimationFrame(poll);
    };

    rafId.current = requestAnimationFrame(poll);
    return () => cancelAnimationFrame(rafId.current);
  }, [enabled]);
}

/**
 * Visual prompt style. `keyboard` is the default when no gamepad is
 * detected — Big Picture mode then shows keyboard key glyphs (Enter, Esc,
 * Tab) instead of cross/circle/L1/R1, so the hints actually match what
 * the user is pressing.
 */
export type ControllerKind = 'playstation' | 'xbox' | 'keyboard';

/**
 * Tracks whether at least one gamepad is currently plugged in and which
 * family it belongs to. When nothing is connected we report `keyboard`
 * so the UI can render keyboard hints instead of generic controller
 * glyphs. Plugging a controller in mid-session swaps to its family
 * automatically; unplugging reverts to keyboard.
 */
export function useGamepad(): { connected: boolean; kind: ControllerKind } {
  const [state, setState] = useState<{ connected: boolean; kind: ControllerKind }>(() => {
    if (typeof navigator === 'undefined' || !navigator.getGamepads) {
      return { connected: false, kind: 'keyboard' };
    }
    const gp = Array.from(navigator.getGamepads()).find((g) => g !== null);
    return {
      connected: !!gp,
      kind: gp ? detectKind(gp.id) : 'keyboard',
    };
  });

  useEffect(() => {
    const onConnect = (e: GamepadEvent) => {
      setState({ connected: true, kind: detectKind(e.gamepad.id) });
    };
    const onDisconnect = () => {
      const remaining = Array.from(navigator.getGamepads()).find((g) => g !== null);
      setState({
        connected: !!remaining,
        kind: remaining ? detectKind(remaining.id) : 'keyboard',
      });
    };
    window.addEventListener('gamepadconnected', onConnect);
    window.addEventListener('gamepaddisconnected', onDisconnect);
    return () => {
      window.removeEventListener('gamepadconnected', onConnect);
      window.removeEventListener('gamepaddisconnected', onDisconnect);
    };
  }, []);

  return state;
}

export function detectKind(id?: string): ControllerKind {
  if (!id) return 'keyboard';
  const s = id.toLowerCase();
  if (s.includes('dualshock') || s.includes('dualsense') || s.includes('sony') || s.includes('054c')) {
    return 'playstation';
  }
  if (s.includes('xbox') || s.includes('xinput') || s.includes('045e')) {
    return 'xbox';
  }
  // Unrecognised controller — fall back to PlayStation glyphs since
  // the Standard Gamepad API mapping is identical and most generic
  // pads in 2026 are PS-shaped.
  return 'playstation';
}

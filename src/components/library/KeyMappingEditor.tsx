import { useEffect, useRef, useState } from 'react';
import { Check, RotateCcw, Trash2 } from 'lucide-react';
import { api } from '../../api';
import type { KeyMappingInput } from '../../types';
import { Button } from '../ui/Button';

// ---------------------------------------------------------------------------
// All gamepad inputs that can be mapped
// ---------------------------------------------------------------------------

const GAMEPAD_INPUTS: { id: string; label: string }[] = [
  // Face buttons
  { id: 'South',         label: 'Cross / A' },
  { id: 'East',          label: 'Circle / B' },
  { id: 'West',          label: 'Square / X' },
  { id: 'North',         label: 'Triangle / Y' },
  // Shoulder / trigger
  { id: 'LeftTrigger',   label: 'L1 / LB' },
  { id: 'RightTrigger',  label: 'R1 / RB' },
  { id: 'LeftTrigger2',  label: 'L2 / LT' },
  { id: 'RightTrigger2', label: 'R2 / RT' },
  // D-Pad
  { id: 'DPadUp',        label: 'D-Pad Up' },
  { id: 'DPadDown',      label: 'D-Pad Down' },
  { id: 'DPadLeft',      label: 'D-Pad Left' },
  { id: 'DPadRight',     label: 'D-Pad Right' },
  // Left stick
  { id: 'LeftStickUp',    label: 'L-Stick Up' },
  { id: 'LeftStickDown',  label: 'L-Stick Down' },
  { id: 'LeftStickLeft',  label: 'L-Stick Left' },
  { id: 'LeftStickRight', label: 'L-Stick Right' },
  { id: 'LeftThumb',      label: 'L3 / L-Click' },
  // Right stick
  { id: 'RightStickUp',    label: 'R-Stick Up' },
  { id: 'RightStickDown',  label: 'R-Stick Down' },
  { id: 'RightStickLeft',  label: 'R-Stick Left' },
  { id: 'RightStickRight', label: 'R-Stick Right' },
  { id: 'RightThumb',      label: 'R3 / R-Click' },
  // Menu buttons
  { id: 'Select',        label: 'Select / Share' },
  { id: 'Start',         label: 'Start / Options' },
];

// ---------------------------------------------------------------------------
// Default preset — common RPG Maker / retro game layout
// ---------------------------------------------------------------------------

const DEFAULT_PRESET: KeyMappingInput[] = [
  { gamepad_input: 'South',         keyboard_key: 'Z' },
  { gamepad_input: 'East',          keyboard_key: 'X' },
  { gamepad_input: 'West',          keyboard_key: 'C' },
  { gamepad_input: 'North',         keyboard_key: 'V' },
  { gamepad_input: 'LeftTrigger',   keyboard_key: 'Q' },
  { gamepad_input: 'RightTrigger',  keyboard_key: 'W' },
  { gamepad_input: 'LeftTrigger2',  keyboard_key: 'A' },
  { gamepad_input: 'RightTrigger2', keyboard_key: 'S' },
  { gamepad_input: 'DPadUp',        keyboard_key: 'ArrowUp' },
  { gamepad_input: 'DPadDown',      keyboard_key: 'ArrowDown' },
  { gamepad_input: 'DPadLeft',      keyboard_key: 'ArrowLeft' },
  { gamepad_input: 'DPadRight',     keyboard_key: 'ArrowRight' },
  { gamepad_input: 'LeftStickUp',    keyboard_key: 'ArrowUp' },
  { gamepad_input: 'LeftStickDown',  keyboard_key: 'ArrowDown' },
  { gamepad_input: 'LeftStickLeft',  keyboard_key: 'ArrowLeft' },
  { gamepad_input: 'LeftStickRight', keyboard_key: 'ArrowRight' },
  { gamepad_input: 'Select',        keyboard_key: 'Escape' },
  { gamepad_input: 'Start',         keyboard_key: 'Enter' },
];

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

function displayKey(key: string): string {
  if (!key) return '—';
  const aliases: Record<string, string> = {
    ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→',
    Space: 'Space', Enter: '↵ Enter', Escape: 'Esc', Tab: 'Tab',
    ShiftLeft: 'L-Shift', ShiftRight: 'R-Shift',
    ControlLeft: 'L-Ctrl', ControlRight: 'R-Ctrl',
    AltLeft: 'L-Alt', AltRight: 'R-Alt',
    Backspace: '⌫', Delete: 'Del',
  };
  return aliases[key] ?? key;
}

/** Convert a browser KeyboardEvent.key to our canonical key name. */
function normalizeKey(key: string, code: string): string | null {
  // Letters — use uppercase letter.
  if (/^[a-zA-Z]$/.test(key)) return key.toUpperCase();
  // Digits.
  if (/^[0-9]$/.test(key)) return key;
  // Function keys.
  if (/^F\d{1,2}$/.test(key)) return key;
  // Arrow keys — browser returns "ArrowUp" etc.
  if (key.startsWith('Arrow')) return key;
  // Named keys.
  const map: Record<string, string> = {
    ' ':         'Space',
    'Enter':     'Enter',
    'Escape':    'Escape',
    'Tab':       'Tab',
    'Backspace': 'Backspace',
    'Delete':    'Delete',
    'Insert':    'Insert',
    'Home':      'Home',
    'End':       'End',
    'PageUp':    'PageUp',
    'PageDown':  'PageDown',
  };
  if (key in map) return map[key];
  // Shift / Ctrl / Alt — distinguish left/right via code.
  if (key === 'Shift')   return code === 'ShiftRight'   ? 'ShiftRight'   : 'ShiftLeft';
  if (key === 'Control') return code === 'ControlRight' ? 'ControlRight' : 'ControlLeft';
  if (key === 'Alt')     return code === 'AltRight'     ? 'AltRight'     : 'AltLeft';
  // Numpad.
  if (code.startsWith('Numpad') && /^\d$/.test(key)) return `Numpad${key}`;
  return null;
}

// ---------------------------------------------------------------------------
// Component
// ---------------------------------------------------------------------------

interface Props {
  gameId: string;
}

export function KeyMappingEditor({ gameId }: Props) {
  // mapping state: gamepad_input → keyboard_key
  const [mapping, setMapping] = useState<Record<string, string>>({});
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  // id of the row currently awaiting a key press
  const [capturing, setCapturing] = useState<string | null>(null);
  const captureRef = useRef<string | null>(null);

  useEffect(() => {
    api.keyMapping.list(gameId).then((rows) => {
      const m: Record<string, string> = {};
      rows.forEach((r) => { m[r.gamepad_input] = r.keyboard_key; });
      setMapping(m);
      setLoading(false);
    }).catch(() => setLoading(false));
  }, [gameId]);

  // Global keydown listener when capturing.
  useEffect(() => {
    if (!capturing) return;
    const handler = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const canonical = normalizeKey(e.key, e.code);
      if (!canonical) return;
      const input = captureRef.current;
      if (!input) return;
      setMapping((prev) => ({ ...prev, [input]: canonical }));
      setCapturing(null);
      captureRef.current = null;
    };
    window.addEventListener('keydown', handler, { capture: true });
    return () => window.removeEventListener('keydown', handler, { capture: true });
  }, [capturing]);

  const startCapture = (inputId: string) => {
    captureRef.current = inputId;
    setCapturing(inputId);
  };

  const clearRow = (inputId: string) => {
    setMapping((prev) => {
      const next = { ...prev };
      delete next[inputId];
      return next;
    });
  };

  const loadPreset = () => {
    const m: Record<string, string> = {};
    DEFAULT_PRESET.forEach((p) => { m[p.gamepad_input] = p.keyboard_key; });
    setMapping(m);
  };

  const clearAll = () => setMapping({});

  const handleSave = async () => {
    setSaving(true);
    setSaved(false);
    try {
      const inputs: KeyMappingInput[] = Object.entries(mapping)
        .filter(([, v]) => v)
        .map(([gamepad_input, keyboard_key]) => ({ gamepad_input, keyboard_key }));
      await api.keyMapping.save(gameId, inputs);
      setSaved(true);
      setTimeout(() => setSaved(false), 2000);
    } catch {
      // Swallow — next save attempt will retry.
    } finally {
      setSaving(false);
    }
  };

  if (loading) {
    return <p className="text-[11px] text-zinc-500 mt-3">Loading mappings…</p>;
  }

  return (
    <div className="mt-3 border border-zinc-700 rounded-xl bg-zinc-900/60 overflow-hidden">
      {/* Header toolbar */}
      <div className="flex items-center justify-between px-3 py-2 border-b border-zinc-700 bg-zinc-800/60">
        <span className="text-[11px] font-semibold text-zinc-300">Key Mapping</span>
        <div className="flex items-center gap-1.5">
          <Button variant="secondary" size="sm" onClick={loadPreset} title="Load RPG Maker / retro preset">
            <RotateCcw size={11} className="mr-1" /> Preset
          </Button>
          <Button variant="secondary" size="sm" onClick={clearAll} title="Clear all mappings">
            <Trash2 size={11} className="mr-1" /> Clear All
          </Button>
          <Button
            variant="primary"
            size="sm"
            onClick={handleSave}
            disabled={saving}
            className={saved ? 'bg-emerald-600 border-emerald-500' : ''}
          >
            {saved ? <><Check size={11} className="mr-1" /> Saved</> : saving ? 'Saving…' : 'Save'}
          </Button>
        </div>
      </div>

      {/* Mapping rows */}
      <div className="divide-y divide-zinc-800 max-h-72 overflow-y-auto">
        {GAMEPAD_INPUTS.map(({ id, label }) => {
          const isCapturing = capturing === id;
          const key = mapping[id] ?? '';
          return (
            <div key={id} className="flex items-center justify-between px-3 py-1.5 hover:bg-zinc-800/40">
              <span className="text-[11px] text-zinc-400 w-36 shrink-0">{label}</span>
              <div className="flex items-center gap-1.5 flex-1 justify-end">
                <button
                  type="button"
                  onClick={() => isCapturing ? setCapturing(null) : startCapture(id)}
                  className={[
                    'min-w-[5.5rem] px-2 py-1 rounded text-[11px] border transition-colors text-center',
                    isCapturing
                      ? 'bg-violet-600/30 border-violet-500 text-violet-300 animate-pulse'
                      : key
                        ? 'bg-zinc-700 border-zinc-600 text-zinc-200 hover:border-zinc-400'
                        : 'bg-zinc-800 border-zinc-700 text-zinc-500 hover:border-zinc-500',
                  ].join(' ')}
                >
                  {isCapturing ? 'Press a key…' : displayKey(key)}
                </button>
                {key && !isCapturing && (
                  <button
                    type="button"
                    onClick={() => clearRow(id)}
                    className="text-zinc-600 hover:text-zinc-400 transition-colors"
                    title="Clear"
                  >
                    <Trash2 size={11} />
                  </button>
                )}
              </div>
            </div>
          );
        })}
      </div>

      <p className="px-3 py-1.5 text-[10px] text-zinc-600 border-t border-zinc-800">
        Click a key button, then press the keyboard key you want to assign. Save when done.
      </p>
    </div>
  );
}

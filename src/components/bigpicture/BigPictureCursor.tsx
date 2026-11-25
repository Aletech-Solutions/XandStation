import { useEffect, useRef, useState } from 'react';

const RIGHT_STICK_DEAD_ZONE = 0.12;
/** px moved per animation frame at full stick deflection. */
const CURSOR_SPEED = 14;

/**
 * Renders a custom cursor for Big Picture mode that:
 *  - Follows the real mouse pointer
 *  - Can also be driven by the right analog stick (axes 2 & 3)
 *  - Right-stick button (R3, button 11) fires a click at the cursor position
 *
 * Mount this inside the BigPicturePage root so it only activates there.
 * The parent must have `cursor-none` / `style={{ cursor: 'none' }}`.
 */
export function BigPictureCursor() {
  const [pos, setPos] = useState(() => ({
    x: typeof window !== 'undefined' ? window.innerWidth / 2 : 960,
    y: typeof window !== 'undefined' ? window.innerHeight / 2 : 540,
  }));
  // Whether to show the cursor at all (hidden until first mouse/stick input)
  const [visible, setVisible] = useState(false);
  const [pressing, setPressing] = useState(false);

  const posRef = useRef(pos);
  const rafRef = useRef(0);
  const prevR3Ref = useRef(false);

  // Keep posRef in sync so RAF closure always has the latest coords.
  useEffect(() => {
    posRef.current = pos;
  }, [pos]);

  // ── Real mouse: sync cursor to pointer position ───────────────────────
  useEffect(() => {
    const onMove = (e: MouseEvent) => {
      setVisible(true);
      setPos({ x: e.clientX, y: e.clientY });
    };
    const onDown = () => setPressing(true);
    const onUp = () => setPressing(false);
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mousedown', onDown);
    window.addEventListener('mouseup', onUp);
    return () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('mouseup', onUp);
    };
  }, []);

  // ── Right stick: move cursor + R3 click ──────────────────────────────
  useEffect(() => {
    const tick = () => {
      const gp = Array.from(navigator.getGamepads()).find((g) => g !== null);
      if (gp) {
        const rx = gp.axes[2] ?? 0;
        const ry = gp.axes[3] ?? 0;

        if (Math.abs(rx) > RIGHT_STICK_DEAD_ZONE || Math.abs(ry) > RIGHT_STICK_DEAD_ZONE) {
          setVisible(true);
          setPos((prev) => {
            // Quadratic response: small deflections are precise, large are fast.
            const speedX = rx * Math.abs(rx) * CURSOR_SPEED;
            const speedY = ry * Math.abs(ry) * CURSOR_SPEED;
            return {
              x: Math.max(0, Math.min(window.innerWidth - 1, prev.x + speedX)),
              y: Math.max(0, Math.min(window.innerHeight - 1, prev.y + speedY)),
            };
          });
        }

        // R3 (right stick press, button 11) = left click
        const r3 = gp.buttons[11]?.pressed ?? false;
        if (r3 !== prevR3Ref.current) {
          setPressing(r3);
          if (r3) {
            const { x, y } = posRef.current;
            const target = document.elementFromPoint(x, y);
            if (target) {
              target.dispatchEvent(
                new MouseEvent('mousedown', { bubbles: true, cancelable: true, clientX: x, clientY: y })
              );
            }
          } else {
            const { x, y } = posRef.current;
            const target = document.elementFromPoint(x, y);
            if (target) {
              target.dispatchEvent(
                new MouseEvent('mouseup', { bubbles: true, cancelable: true, clientX: x, clientY: y })
              );
              target.dispatchEvent(
                new MouseEvent('click', { bubbles: true, cancelable: true, clientX: x, clientY: y })
              );
            }
          }
          prevR3Ref.current = r3;
        }
      }

      rafRef.current = requestAnimationFrame(tick);
    };

    rafRef.current = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafRef.current);
  }, []);

  if (!visible) return null;

  return (
    <div
      className="pointer-events-none fixed z-[9999] select-none"
      style={{ left: pos.x, top: pos.y, transform: 'translate(-4px, -4px)' }}
      aria-hidden
    >
      {/* Outer glow ring — expands slightly on press */}
      <div
        className="absolute rounded-full border transition-all duration-75"
        style={{
          width: pressing ? 28 : 32,
          height: pressing ? 28 : 32,
          top: pressing ? -10 : -12,
          left: pressing ? -10 : -12,
          borderColor: 'rgba(255,255,255,0.35)',
          borderWidth: 1.5,
          boxShadow: pressing
            ? '0 0 8px 2px rgba(255,255,255,0.25)'
            : '0 0 12px 3px rgba(255,255,255,0.15)',
          background: 'transparent',
        }}
      />
      {/* Inner filled dot */}
      <div
        className="rounded-full transition-all duration-75"
        style={{
          width: pressing ? 6 : 8,
          height: pressing ? 6 : 8,
          marginTop: pressing ? 1 : 0,
          marginLeft: pressing ? 1 : 0,
          background: 'white',
          boxShadow: '0 1px 4px rgba(0,0,0,0.6)',
          opacity: pressing ? 0.85 : 1,
        }}
      />
    </div>
  );
}

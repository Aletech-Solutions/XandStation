import { useCallback, useEffect, useState } from 'react';
import { DEFAULT_THEME } from '../../api';
import {
  applyTheme,
  exportTheme,
  importTheme,
  loadTheme,
  saveTheme,
} from '../../hooks/useTheme';
import type { ThemeConfig } from '../../types';

// ─── Helper: labeled row ─────────────────────────────────────────────────────

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex items-center gap-3">
      <span className="w-44 shrink-0 text-sm text-zinc-400">{label}</span>
      <div className="flex-1">{children}</div>
    </div>
  );
}

// ─── Helper: section title ───────────────────────────────────────────────────

function SectionTitle({ children }: { children: React.ReactNode }) {
  return (
    <h3 className="text-xs font-semibold uppercase tracking-wider text-zinc-500 mb-3 mt-1">
      {children}
    </h3>
  );
}

// ─── Main component ──────────────────────────────────────────────────────────

export function CustomizeTab() {
  const [theme, setTheme] = useState<ThemeConfig>({ ...DEFAULT_THEME });
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    loadTheme().then(setTheme).catch(console.error);
  }, []);

  // Live-preview: apply every time `theme` changes
  useEffect(() => {
    applyTheme(theme);
  }, [theme]);

  const update = useCallback(<K extends keyof ThemeConfig>(key: K, value: ThemeConfig[K]) => {
    setTheme((prev) => ({ ...prev, [key]: value }));
  }, []);

  const handleSave = async () => {
    try {
      await saveTheme(theme);
      setSaved(true);
      setTimeout(() => setSaved(false), 2000);
    } catch (e) {
      setError(String(e));
    }
  };

  const handleReset = async () => {
    setTheme({ ...DEFAULT_THEME });
    try {
      await saveTheme({ ...DEFAULT_THEME });
    } catch (e) {
      setError(String(e));
    }
  };

  const handleExport = () => {
    exportTheme(theme);
  };

  const handleImport = async () => {
    try {
      const imported = await importTheme();
      if (!imported) return;
      setTheme(imported);
      await saveTheme(imported);
    } catch (e) {
      setError(`Import failed: ${String(e)}`);
    }
  };

  return (
    <div className="space-y-6">
      {/* ── Branding ─────────────────────────────────────────────── */}
      <div>
        <SectionTitle>Branding</SectionTitle>
        <div className="space-y-3">
          <Row label="App Title">
            <input
              type="text"
              value={theme.appTitle}
              onChange={(e) => update('appTitle', e.target.value)}
              className="w-full rounded bg-zinc-800 border border-zinc-700 px-3 py-1.5 text-sm text-zinc-100 focus:outline-none focus:border-violet-500"
            />
          </Row>
          <Row label="App Subtitle">
            <input
              type="text"
              value={theme.appSubtitle}
              onChange={(e) => update('appSubtitle', e.target.value)}
              className="w-full rounded bg-zinc-800 border border-zinc-700 px-3 py-1.5 text-sm text-zinc-100 focus:outline-none focus:border-violet-500"
            />
          </Row>
          <Row label="Title Font Size (px)">
            <div className="flex items-center gap-3">
              <input
                type="range"
                min={12}
                max={36}
                value={theme.titleFontSize}
                onChange={(e) => update('titleFontSize', Number(e.target.value))}
                className="flex-1 accent-violet-500"
              />
              <span className="w-10 text-right text-sm text-zinc-300">{theme.titleFontSize}px</span>
            </div>
          </Row>
        </div>
      </div>

      {/* ── Splash Screen ───────────────────────────────────────── */}
      <div>
        <SectionTitle>Splash Screen</SectionTitle>
        <div className="space-y-3">
          <Row label="Splash Title">
            <input
              type="text"
              value={theme.splashTitle}
              onChange={(e) => update('splashTitle', e.target.value)}
              className="w-full rounded bg-zinc-800 border border-zinc-700 px-3 py-1.5 text-sm text-zinc-100 focus:outline-none focus:border-violet-500"
            />
          </Row>
          <Row label="Splash Subtitle">
            <input
              type="text"
              value={theme.splashSubtitle}
              onChange={(e) => update('splashSubtitle', e.target.value)}
              className="w-full rounded bg-zinc-800 border border-zinc-700 px-3 py-1.5 text-sm text-zinc-100 focus:outline-none focus:border-violet-500"
            />
          </Row>
        </div>
      </div>

      {/* ── Big Picture ──────────────────────────────────────────── */}
      <div>
        <SectionTitle>Big Picture Mode</SectionTitle>
        <div className="space-y-3">
          <Row label="Wordmark Font Size (px)">
            <div className="flex items-center gap-3">
              <input
                type="range"
                min={12}
                max={48}
                value={theme.bpTitleFontSize}
                onChange={(e) => update('bpTitleFontSize', Number(e.target.value))}
                className="flex-1 accent-violet-500"
              />
              <span className="w-10 text-right text-sm text-zinc-300">{theme.bpTitleFontSize}px</span>
            </div>
          </Row>
          <Row label="Wordmark Color">
            <div className="flex items-center gap-2">
              <input
                type="color"
                value={theme.bpTitleColor}
                onChange={(e) => update('bpTitleColor', e.target.value)}
                className="h-8 w-10 cursor-pointer rounded border-0 bg-transparent p-0"
              />
              <input
                type="text"
                value={theme.bpTitleColor}
                onChange={(e) => update('bpTitleColor', e.target.value)}
                className="flex-1 rounded bg-zinc-800 border border-zinc-700 px-3 py-1.5 text-sm font-mono text-zinc-100 focus:outline-none focus:border-violet-500"
              />
            </div>
          </Row>
          <Row label="Chip Font Size (px)">
            <div className="flex items-center gap-3">
              <input
                type="range"
                min={8}
                max={24}
                value={theme.chipFontSize}
                onChange={(e) => update('chipFontSize', Number(e.target.value))}
                className="flex-1 accent-violet-500"
              />
              <span className="w-10 text-right text-sm text-zinc-300">{theme.chipFontSize}px</span>
            </div>
          </Row>
          <Row label="Chip Active Color">
            <div className="flex items-center gap-2">
              <input
                type="color"
                value={theme.chipActiveColor}
                onChange={(e) => update('chipActiveColor', e.target.value)}
                className="h-8 w-10 cursor-pointer rounded border-0 bg-transparent p-0"
              />
              <input
                type="text"
                value={theme.chipActiveColor}
                onChange={(e) => update('chipActiveColor', e.target.value)}
                className="flex-1 rounded bg-zinc-800 border border-zinc-700 px-3 py-1.5 text-sm font-mono text-zinc-100 focus:outline-none focus:border-violet-500"
              />
            </div>
          </Row>
          <Row label="Chip Inactive Color">
            <div className="flex items-center gap-2">
              <input
                type="color"
                value={theme.chipInactiveColor}
                onChange={(e) => update('chipInactiveColor', e.target.value)}
                className="h-8 w-10 cursor-pointer rounded border-0 bg-transparent p-0"
              />
              <input
                type="text"
                value={theme.chipInactiveColor}
                onChange={(e) => update('chipInactiveColor', e.target.value)}
                className="flex-1 rounded bg-zinc-800 border border-zinc-700 px-3 py-1.5 text-sm font-mono text-zinc-100 focus:outline-none focus:border-violet-500"
              />
            </div>
          </Row>
        </div>
      </div>

      {/* ── Accent Color ─────────────────────────────────────────── */}
      <div>
        <SectionTitle>Accent Color</SectionTitle>
        <div className="space-y-3">
          <Row label="Hue (0–360)">
            <div className="flex items-center gap-3">
              <input
                type="range"
                min={0}
                max={360}
                value={theme.accentHue}
                onChange={(e) => update('accentHue', Number(e.target.value))}
                className="flex-1"
                style={{
                  background: `linear-gradient(to right, hsl(0 70% 55%), hsl(60 70% 55%), hsl(120 70% 55%), hsl(180 70% 55%), hsl(240 70% 55%), hsl(300 70% 55%), hsl(360 70% 55%))`,
                }}
              />
              <span
                className="w-10 h-6 rounded border border-zinc-700"
                style={{ background: `hsl(${theme.accentHue} ${theme.accentSaturation}% 55%)` }}
              />
            </div>
          </Row>
          <Row label="Saturation (%)">
            <div className="flex items-center gap-3">
              <input
                type="range"
                min={0}
                max={100}
                value={theme.accentSaturation}
                onChange={(e) => update('accentSaturation', Number(e.target.value))}
                className="flex-1 accent-violet-500"
              />
              <span className="w-10 text-right text-sm text-zinc-300">{theme.accentSaturation}%</span>
            </div>
          </Row>
        </div>
      </div>

      {/* ── Backgrounds ──────────────────────────────────────────── */}
      <div>
        <SectionTitle>Backgrounds</SectionTitle>
        <div className="space-y-3">
          {(
            [
              ['bgPrimary', 'Main Background'],
              ['bgSidebar', 'Sidebar Background'],
              ['bgCard', 'Card / Panel Background'],
            ] as const
          ).map(([key, label]) => (
            <Row key={key} label={label}>
              <div className="flex items-center gap-2">
                <input
                  type="color"
                  value={theme[key]}
                  onChange={(e) => update(key, e.target.value)}
                  className="h-8 w-10 cursor-pointer rounded border-0 bg-transparent p-0"
                />
                <input
                  type="text"
                  value={theme[key]}
                  onChange={(e) => update(key, e.target.value)}
                  className="flex-1 rounded bg-zinc-800 border border-zinc-700 px-3 py-1.5 text-sm font-mono text-zinc-100 focus:outline-none focus:border-violet-500"
                />
              </div>
            </Row>
          ))}
        </div>
      </div>

      {/* ── Text ─────────────────────────────────────────────────── */}
      <div>
        <SectionTitle>Text</SectionTitle>
        <div className="space-y-3">
          {(
            [
              ['textPrimary', 'Primary Text'],
              ['textSecondary', 'Secondary Text'],
              ['textMuted', 'Muted / Placeholder'],
            ] as const
          ).map(([key, label]) => (
            <Row key={key} label={label}>
              <div className="flex items-center gap-2">
                <input
                  type="color"
                  value={theme[key]}
                  onChange={(e) => update(key, e.target.value)}
                  className="h-8 w-10 cursor-pointer rounded border-0 bg-transparent p-0"
                />
                <input
                  type="text"
                  value={theme[key]}
                  onChange={(e) => update(key, e.target.value)}
                  className="flex-1 rounded bg-zinc-800 border border-zinc-700 px-3 py-1.5 text-sm font-mono text-zinc-100 focus:outline-none focus:border-violet-500"
                />
              </div>
            </Row>
          ))}
        </div>
      </div>

      {/* ── Borders & Layout ─────────────────────────────────────── */}
      <div>
        <SectionTitle>Borders &amp; Layout</SectionTitle>
        <div className="space-y-3">
          <Row label="Border Color">
            <div className="flex items-center gap-2">
              <input
                type="color"
                value={theme.borderColor}
                onChange={(e) => update('borderColor', e.target.value)}
                className="h-8 w-10 cursor-pointer rounded border-0 bg-transparent p-0"
              />
              <input
                type="text"
                value={theme.borderColor}
                onChange={(e) => update('borderColor', e.target.value)}
                className="flex-1 rounded bg-zinc-800 border border-zinc-700 px-3 py-1.5 text-sm font-mono text-zinc-100 focus:outline-none focus:border-violet-500"
              />
            </div>
          </Row>
          <Row label="Sidebar Width (px)">
            <div className="flex items-center gap-3">
              <input
                type="range"
                min={200}
                max={400}
                value={theme.sidebarWidth}
                onChange={(e) => update('sidebarWidth', Number(e.target.value))}
                className="flex-1 accent-violet-500"
              />
              <span className="w-12 text-right text-sm text-zinc-300">{theme.sidebarWidth}px</span>
            </div>
          </Row>
        </div>
      </div>

      {/* ── Error ────────────────────────────────────────────────── */}
      {error && (
        <p className="rounded bg-red-900/40 border border-red-700 px-3 py-2 text-sm text-red-300">
          {error}
        </p>
      )}

      {/* ── Actions ──────────────────────────────────────────────── */}
      <div className="flex flex-wrap gap-2 pt-2 border-t border-zinc-800">
        <button
          onClick={handleSave}
          className="rounded px-4 py-1.5 text-sm font-medium bg-violet-600 hover:bg-violet-500 text-white transition-colors"
        >
          {saved ? '✓ Saved' : 'Save'}
        </button>
        <button
          onClick={handleReset}
          className="rounded px-4 py-1.5 text-sm font-medium bg-zinc-700 hover:bg-zinc-600 text-zinc-100 transition-colors"
        >
          Reset to Default
        </button>
        <button
          onClick={handleExport}
          className="rounded px-4 py-1.5 text-sm font-medium bg-zinc-700 hover:bg-zinc-600 text-zinc-100 transition-colors"
        >
          Export Theme
        </button>
        <button
          onClick={handleImport}
          className="rounded px-4 py-1.5 text-sm font-medium bg-zinc-700 hover:bg-zinc-600 text-zinc-100 transition-colors"
        >
          Import Theme
        </button>
      </div>
    </div>
  );
}

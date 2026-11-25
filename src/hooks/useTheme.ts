import { api, DEFAULT_THEME, THEME_SETTING_KEY } from '../api';
import type { ThemeConfig } from '../types';

// ─── CSS variable application ────────────────────────────────────────────────

export function applyTheme(config: ThemeConfig): void {
  const root = document.documentElement.style;
  root.setProperty('--accent-h', String(config.accentHue));
  root.setProperty('--accent-s', `${config.accentSaturation}%`);
  root.setProperty('--bg-primary', config.bgPrimary);
  root.setProperty('--bg-sidebar', config.bgSidebar);
  root.setProperty('--bg-card', config.bgCard);
  root.setProperty('--text-primary', config.textPrimary);
  root.setProperty('--text-secondary', config.textSecondary);
  root.setProperty('--text-muted', config.textMuted);
  root.setProperty('--border-color', config.borderColor);
  root.setProperty('--sidebar-width', `${config.sidebarWidth}px`);
  root.setProperty('--title-font-size', `${config.titleFontSize}px`);
  root.setProperty('--bp-title-font-size', `${config.bpTitleFontSize}px`);
  root.setProperty('--bp-title-color', config.bpTitleColor);
  root.setProperty('--chip-font-size', `${config.chipFontSize}px`);
  root.setProperty('--chip-active-color', config.chipActiveColor);
  root.setProperty('--chip-inactive-color', config.chipInactiveColor);
}

// ─── Persistence ─────────────────────────────────────────────────────────────

export async function loadTheme(): Promise<ThemeConfig> {
  try {
    const raw = await api.rawSetting.get(THEME_SETTING_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<ThemeConfig>;
      return { ...DEFAULT_THEME, ...parsed };
    }
  } catch {
    // Fall through to defaults on any error
  }
  return { ...DEFAULT_THEME };
}

export async function saveTheme(config: ThemeConfig): Promise<void> {
  await api.rawSetting.set(THEME_SETTING_KEY, JSON.stringify(config));
  applyTheme(config);
}

// ─── Export / Import (browser-native, no plugin-fs required) ─────────────────

export function exportTheme(config: ThemeConfig): void {
  const json = JSON.stringify(config, null, 2);
  const blob = new Blob([json], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = 'xandstation-theme.json';
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}

export function importTheme(): Promise<ThemeConfig | null> {
  return new Promise((resolve, reject) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = '.json,application/json';
    input.onchange = () => {
      const file = input.files?.[0];
      if (!file) {
        resolve(null);
        return;
      }
      const reader = new FileReader();
      reader.onload = (e) => {
        try {
          const parsed = JSON.parse(e.target?.result as string) as Partial<ThemeConfig>;
          resolve({ ...DEFAULT_THEME, ...parsed });
        } catch {
          reject(new Error('Invalid JSON file'));
        }
      };
      reader.onerror = () => reject(new Error('Failed to read file'));
      reader.readAsText(file);
    };
    // Resolve null if dialog is dismissed without selecting a file
    input.oncancel = () => resolve(null);
    document.body.appendChild(input);
    input.click();
    document.body.removeChild(input);
  });
}

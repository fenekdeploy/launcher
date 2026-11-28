/**
 * Shows the theme: its colours and shape go on the root element as custom
 * properties (the CSP allows no inline style sheets, the CSSOM is fine), text size as the
 * root's font size, animations off as `data-motion`. A copy is kept in local storage for
 * the first paint and for the console window, which cannot read settings.
 */
import type { Appearance, Density, OwnTheme, TextSize } from '../../lib/contracts';
import { decodeTheme, encodeTheme } from './code';
import { lookOf, ownTheme, PRESETS, shapeTokens, textSize, themeTokens } from './palette';

export const APPEARANCE_STORAGE_KEY = 'launcher.appearance';

/** What a window needs to show the theme. */
export interface Shown {
  palette: string;
  /** The own theme in use, if one is. */
  own: OwnTheme | null;
  textSize: TextSize;
  density: Density;
  highContrast: boolean;
  motion: boolean;
}

export function shownOf(appearance: Appearance): Shown {
  return {
    palette: appearance.palette,
    own: ownTheme(appearance),
    textSize: appearance.textSize,
    density: appearance.density,
    highContrast: appearance.highContrast,
    motion: appearance.motion,
  };
}

let current: Shown | null = null;
let painted: string[] = [];
let listening = false;

/** Shows a theme and keeps it right when the system turns dark or light. */
export function showAppearance(shown: Shown | null): void {
  current = shown;
  paint();
  if (!listening && typeof window.matchMedia === 'function') {
    listening = true;
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', paint);
  }
}

function isDark(): boolean {
  const mode = document.documentElement.dataset.theme;
  if (mode === 'dark') return true;
  if (mode === 'light') return false;
  return typeof window.matchMedia === 'function'
    ? window.matchMedia('(prefers-color-scheme: dark)').matches
    : false;
}

function paint(): void {
  const root = document.documentElement;
  const tokens = current === null ? {} : tokensOf(current, isDark());
  for (const name of painted) {
    if (!(name in tokens)) root.style.removeProperty(name);
  }
  for (const [name, value] of Object.entries(tokens)) root.style.setProperty(name, value);
  painted = Object.keys(tokens);
  root.style.fontSize =
    current === null || current.textSize === 'normal' ? '' : textSize(current.textSize);
  if (current !== null && !current.motion) {
    root.dataset.motion = 'off';
  } else {
    delete root.dataset.motion;
  }
}

/** Every custom property a theme sets; none for "Greenery" (verstak) as tokens.css has it. */
export function tokensOf(shown: Shown, dark: boolean): Record<string, string> {
  const tokens: Record<string, string> = {};
  const own = shown.own;
  const palette =
    own === null && !PRESETS.some((p) => p.name === shown.palette) ? 'verstak' : shown.palette;
  if (own !== null || palette !== 'verstak' || shown.highContrast) {
    const look = lookOf({ palette, themes: own === null ? [] : [own] }, dark);
    Object.assign(tokens, themeTokens(look, dark, shown.highContrast));
  }
  const corners = own?.corners ?? 'soft';
  if (corners !== 'soft' || shown.density !== 'normal') {
    Object.assign(tokens, shapeTokens(corners, shown.density));
  }
  return tokens;
}

export function storeAppearance(shown: Shown): void {
  try {
    window.localStorage.setItem(
      APPEARANCE_STORAGE_KEY,
      JSON.stringify({
        palette: shown.palette,
        id: shown.own?.id ?? null,
        code: shown.own === null ? null : encodeTheme(shown.own),
        textSize: shown.textSize,
        density: shown.density,
        highContrast: shown.highContrast,
        motion: shown.motion,
      }),
    );
  } catch {
    // Storage is optional; the setting in the core stays authoritative.
  }
}

/** The theme kept last time, or none when nothing (or nothing sound) was kept. */
export function storedAppearance(): Shown | null {
  let data: unknown;
  try {
    const raw = window.localStorage.getItem(APPEARANCE_STORAGE_KEY);
    if (raw === null || raw.length > 2000) return null;
    data = JSON.parse(raw);
  } catch {
    return null;
  }
  if (data === null || typeof data !== 'object') return null;
  const kept = data as Record<string, unknown>;
  let own: OwnTheme | null = null;
  if (
    typeof kept.code === 'string' &&
    typeof kept.id === 'string' &&
    /^[a-z0-9-]{1,40}$/.test(kept.id)
  ) {
    const read = decodeTheme(kept.code);
    if ('theme' in read) own = { ...read.theme, id: kept.id };
  }
  const palette =
    typeof kept.palette === 'string' && kept.palette.length <= 48 ? kept.palette : 'verstak';
  return {
    palette: own === null && palette.startsWith('own:') ? 'verstak' : palette,
    own,
    textSize: kept.textSize === 'small' || kept.textSize === 'large' ? kept.textSize : 'normal',
    density: kept.density === 'compact' ? 'compact' : 'normal',
    highContrast: kept.highContrast === true,
    motion: kept.motion !== false,
  };
}

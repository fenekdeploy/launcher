/**
 * The colours of every theme. A ready theme is a few colours per look; the
 * rest of the design tokens (tokens.css) are worked out from them here, and the ones
 * that carry text are moved until they read at 4.5:1 or better. "Greenery" (verstak) as it is in
 * tokens.css needs no overrides at all.
 */
import type { CSSProperties } from 'react';
import type {
  Appearance,
  Corners,
  Density,
  GroundKind,
  OwnTheme,
  PresetName,
  RailKind,
  TextSize,
} from '../../lib/contracts';
import { contrast, letteringOn, mix, readable, withAlpha, worst } from './colour';

/** The colours a look is made from. */
export interface Look {
  bg: string;
  surface: string;
  border: string;
  text: string;
  muted: string;
  accent: string;
  rail: string;
  /** The bright mark on the rail: counts, the active line. */
  mark: string;
}

export interface Preset {
  name: PresetName;
  light: Look;
  dark: Look;
}

const WHITE = '#ffffff';
const BLACK = '#000000';

/** Text that is not part of every look's own colours. */
const LIGHT_TEXT = { text: '#15231c', muted: '#5b6b61' };
const DARK_TEXT = { text: '#e6efe9', muted: '#9db3a6' };

function light(bg: string, rail: string, accent: string, mark: string, tint: string): Look {
  return {
    bg,
    surface: WHITE,
    border: mix('#d6ded8', tint, 0.25),
    text: mix(LIGHT_TEXT.text, tint, 0.15),
    muted: mix(LIGHT_TEXT.muted, tint, 0.15),
    accent,
    rail,
    mark,
  };
}

function dark(bg: string, surface: string, border: string, rail: string, accent: string): Look {
  return {
    bg,
    surface,
    border,
    text: mix(DARK_TEXT.text, accent, 0.06),
    muted: mix(DARK_TEXT.muted, accent, 0.12),
    accent,
    rail,
    mark: accent,
  };
}

export const PRESETS: readonly Preset[] = [
  {
    name: 'verstak',
    light: {
      bg: '#f3f5f0',
      surface: WHITE,
      border: '#d6ded8',
      text: '#15231c',
      muted: '#5b6b61',
      accent: '#1e7a4c',
      rail: '#123b2a',
      mark: '#3dd68c',
    },
    dark: {
      bg: '#0f1713',
      surface: '#16211b',
      border: '#263a2f',
      text: '#e6efe9',
      muted: '#9db3a6',
      accent: '#3dd68c',
      rail: '#0b2219',
      mark: '#3dd68c',
    },
  },
  {
    name: 'almaz',
    light: light('#f1f5f8', '#12324a', '#1f6fa3', '#5ec8f0', '#12324a'),
    dark: dark('#0e151b', '#152029', '#243645', '#0a1a26', '#5ec8f0'),
  },
  {
    name: 'ametist',
    light: light('#f5f3f8', '#2c1f45', '#6b4bb8', '#b79cf2', '#2c1f45'),
    dark: dark('#14111b', '#1d1828', '#332a45', '#110c1c', '#b79cf2'),
  },
  {
    name: 'pustynya',
    light: light('#f7f3ea', '#4a3417', '#8f5317', '#e6c068', '#4a3417'),
    dark: dark('#17130c', '#211b11', '#3a2f1d', '#120d06', '#e6c068'),
  },
  {
    name: 'nezer',
    light: light('#f7f1ef', '#3d1414', '#b23a2e', '#f08a5d', '#3d1414'),
    dark: dark('#170e0d', '#221514', '#3e2522', '#120808', '#f08a5d'),
  },
  {
    name: 'end',
    light: light('#f4f3ea', '#1d1b2b', '#5f4fa0', '#e8e29a', '#1d1b2b'),
    dark: dark('#100f17', '#1a1924', '#2e2c40', '#0b0a12', '#e8e29a'),
  },
  {
    name: 'glubiny',
    light: light('#eef4f4', '#0e2a2e', '#0f7377', '#3fd7d0', '#0e2a2e'),
    dark: dark('#0a1314', '#111e20', '#1f3437', '#061012', '#3fd7d0'),
  },
  {
    name: 'tundra',
    light: light('#f4f7fa', '#2b3a48', '#3a6d9b', '#a9d4f5', '#2b3a48'),
    dark: dark('#0f1318', '#171d24', '#28323d', '#0b0f14', '#a9d4f5'),
  },
];

export function preset(name: PresetName): Preset {
  return PRESETS.find((p) => p.name === name) ?? (PRESETS[0] as Preset);
}

/** Accent swatches of the editor: [light, dark]. */
export const ACCENTS = [
  { key: 'emerald', light: '#1e7a4c', dark: '#3dd68c' },
  { key: 'diamond', light: '#1f6fa3', dark: '#5ec8f0' },
  { key: 'gold', light: '#8f5317', dark: '#e6c068' },
  { key: 'redstone', light: '#c0392b', dark: '#ff7a59' },
  { key: 'amethyst', light: '#6b4bb8', dark: '#b79cf2' },
  { key: 'copper', light: '#9a4f2c', dark: '#e89a6f' },
  { key: 'teal', light: '#0f7377', dark: '#3fd7d0' },
  { key: 'graphite', light: '#4a5560', dark: '#b8c2cc' },
] as const;

const GROUNDS: Record<Exclude<GroundKind, 'base'>, { light: Ground; dark: Ground }> = {
  neutral: {
    light: { bg: '#f6f6f6', surface: WHITE, border: '#dcdfe2' },
    dark: { bg: '#121314', surface: '#1b1c1e', border: '#2c2e31' },
  },
  warm: {
    light: { bg: '#f7f3ea', surface: '#fffdf8', border: '#e2dacb' },
    dark: { bg: '#17130c', surface: '#211b11', border: '#3a2f1d' },
  },
  cold: {
    light: { bg: '#f1f5f8', surface: WHITE, border: '#d6dee6' },
    dark: { bg: '#0e151b', surface: '#152029', border: '#243645' },
  },
};

interface Ground {
  bg: string;
  surface: string;
  border: string;
}

const GRAPHITE_RAIL = { light: '#1f2428', dark: '#0d0f11' };

/** The colours of an own theme's look, from its base and its choices. */
export function ownLook(theme: OwnTheme, isDark: boolean): Look {
  const base = isDark ? preset(theme.base).dark : preset(theme.base).light;
  const ground = theme.ground === 'base' ? base : GROUNDS[theme.ground][isDark ? 'dark' : 'light'];
  const accent = isDark ? theme.accentDark : theme.accentLight;
  const look: Look = {
    ...base,
    bg: ground.bg,
    surface: ground.surface,
    border: ground.border,
    accent,
    mark: theme.accentDark,
  };
  return { ...look, rail: railColour(theme.rail, look, isDark) };
}

function railColour(kind: RailKind, look: Look, isDark: boolean): string {
  switch (kind) {
    case 'accent':
      // A deep shade of the accent that light lettering reads on.
      return readable(mix(look.mark, BLACK, isDark ? 0.55 : 0.35), ['#e9f0ec'], 7, BLACK);
    case 'graphite':
      return isDark ? GRAPHITE_RAIL.dark : GRAPHITE_RAIL.light;
    case 'ground':
      return look.surface;
    case 'base':
      return look.rail;
  }
}

/** The look that a palette name and the mode stand for. */
export function lookOf(appearance: Pick<Appearance, 'palette' | 'themes'>, isDark: boolean): Look {
  const own = ownTheme(appearance);
  if (own) return ownLook(own, isDark);
  const ready = preset(appearance.palette as PresetName);
  return isDark ? ready.dark : ready.light;
}

export function ownTheme(appearance: Pick<Appearance, 'palette' | 'themes'>): OwnTheme | null {
  if (!appearance.palette.startsWith('own:')) return null;
  const id = appearance.palette.slice(4);
  return appearance.themes.find((theme) => theme.id === id) ?? null;
}

/** The design tokens of a look, as CSS custom properties. */
export function themeTokens(
  look: Look,
  isDark: boolean,
  highContrast = false,
): Record<string, string> {
  const { bg, surface } = look;
  const towardText = isDark ? WHITE : BLACK;
  const sunken = isDark ? mix(bg, surface, 0.35) : mix(bg, look.text, 0.03);
  const raised = isDark ? mix(surface, WHITE, 0.03) : surface;
  const grounds = [bg, surface, sunken, raised];

  const textNeed = highContrast ? 12 : 7;
  const mutedNeed = highContrast ? 7 : 4.6;
  const text = highContrast
    ? isDark
      ? WHITE
      : '#0a0a0a'
    : readable(look.text, grounds, textNeed, towardText);
  const muted = readable(look.muted, grounds, mutedNeed, towardText);
  const text2 = readable(mix(text, muted, 0.4), grounds, highContrast ? 9 : 6, towardText);
  const border = highContrast ? mix(look.border, text, 0.4) : look.border;
  const borderStrong = mix(border, text, highContrast ? 0.3 : 0.15);
  const borderSoft = highContrast ? border : mix(border, surface, 0.45);

  const accent = look.accent;
  const accentContrast = lettering(accent, isDark);
  const accentSoft = mix(surface, accent, isDark ? 0.16 : 0.11);
  const accentText = readable(accent, [...grounds, accentSoft], highContrast ? 7 : 4.6, towardText);
  const accentHover = isDark ? mix(accent, WHITE, 0.15) : mix(accent, BLACK, 0.12);
  // The focus ring: the accent, deepened until it stands out on every ground (3:1).
  const focus = readable(accent, grounds, highContrast ? 4.5 : 3, towardText);
  const hover = mix(surface, text, isDark ? 0.06 : 0.05);

  const mark = look.mark;
  const rail = rails(look, isDark, { text, muted, border, sunken, accentSoft, hover });
  const onMint = rail.markLettering;

  return {
    '--color-bg': bg,
    '--color-surface': surface,
    '--color-surface-solid': surface,
    '--color-surface-raised': raised,
    '--color-surface-sunken': sunken,
    '--color-border': border,
    '--color-border-strong': borderStrong,
    '--color-border-soft': borderSoft,
    '--color-text': text,
    '--color-text-2': text2,
    '--color-text-muted': muted,
    '--color-accent': accent,
    '--color-accent-hover': accentHover,
    '--color-accent-contrast': accentContrast,
    '--color-accent-soft': accentSoft,
    '--color-accent-text': accentText,
    '--color-focus': focus,
    '--color-mint': rail.mark ?? mark,
    '--color-on-mint': onMint,
    '--color-hover': hover,
    '--color-selected': accentSoft,
    '--color-scrim': withAlpha(isDark ? mix(bg, BLACK, 0.6) : look.rail, isDark ? 60 : 38),
    '--color-scrim-soft': withAlpha(isDark ? mix(bg, BLACK, 0.6) : look.rail, isDark ? 40 : 18),
    '--color-neutral-bg': mix(surface, text, isDark ? 0.1 : 0.07),
    '--color-neutral-text': text2,
    '--color-hero-scrim': withAlpha(isDark ? bg : WHITE, isDark ? 82 : 86),
    '--color-bar': surface,
    '--color-rail': rail.rail,
    '--color-rail-hover': rail.hover,
    '--color-rail-active': rail.active,
    '--color-rail-text': rail.text,
    '--color-rail-muted': rail.muted,
    '--color-rail-border': rail.border,
    '--color-rail-field': rail.field,
  };
}

/** Lettering on a filled accent: white when it reads, otherwise a deep shade. */
function lettering(fill: string, isDark: boolean): string {
  if (!isDark && contrast(WHITE, fill) >= 4.5) return WHITE;
  const deep = readable(mix(fill, BLACK, 0.8), [fill], 4.6, BLACK);
  if (contrast(deep, fill) >= 4.5) return deep;
  return letteringOn(fill);
}

interface RailTokens {
  rail: string;
  hover: string;
  active: string;
  text: string;
  muted: string;
  border: string;
  field: string;
  /** The mark when the rail cannot carry the bright one. */
  mark: string | null;
  markLettering: string;
}

function rails(
  look: Look,
  isDark: boolean,
  page: {
    text: string;
    muted: string;
    border: string;
    sunken: string;
    accentSoft: string;
    hover: string;
  },
): RailTokens {
  const rail = look.rail;
  const railIsLight = contrast(rail, BLACK) > contrast(rail, WHITE);
  if (railIsLight) {
    // A rail the colour of the surfaces reads like the page; the mark is the accent.
    return {
      rail,
      hover: page.hover,
      active: page.accentSoft,
      text: readable(page.text, [rail, page.accentSoft], 7, BLACK),
      muted: readable(page.muted, [rail], 4.6, BLACK),
      border: page.border,
      field: page.sunken,
      mark: look.accent,
      markLettering: lettering(look.accent, isDark),
    };
  }
  const active = mix(rail, look.mark, isDark ? 0.18 : 0.2);
  const text = readable(mix(WHITE, look.mark, 0.08), [rail, active], 7, WHITE);
  return {
    rail,
    hover: mix(rail, WHITE, 0.06),
    active,
    text,
    muted: readable(mix(text, rail, 0.35), [rail, active], 4.6, WHITE),
    border: withAlpha(WHITE, isDark ? 8 : 10),
    field: withAlpha(WHITE, isDark ? 6 : 8),
    mark: null,
    markLettering: lettering(look.mark, true),
  };
}

/** How far the accent of a look had to move to read as text, for the editor's note. */
export function accentAdjusted(look: Look, isDark: boolean): string | null {
  const tokens = themeTokens(look, isDark);
  const shown = tokens['--color-accent-text'] as string;
  return shown === look.accent ? null : shown;
}

/** Corners of every theme: [sm, md, lg] in px. */
const CORNERS: Record<Corners, readonly [number, number, number]> = {
  soft: [8, 10, 12],
  sharp: [4, 5, 6],
  pixel: [2, 2, 3],
};

const TEXT_SIZES: Record<TextSize, string> = {
  small: '93.75%',
  normal: '100%',
  large: '106.25%',
};

/** Sizes that are not colours: corners, density. Text size goes on the root's font. */
export function shapeTokens(corners: Corners, density: Density): Record<string, string> {
  const [sm, md, lg] = CORNERS[corners];
  const tokens: Record<string, string> = {
    '--radius-sm': `${String(sm)}px`,
    '--radius-md': `${String(md)}px`,
    '--radius-lg': `${String(lg)}px`,
  };
  if (density === 'compact') {
    tokens['--control-height'] = '2rem';
    tokens['--space-4'] = '0.75rem';
    tokens['--space-6'] = '1.125rem';
    tokens['--space-8'] = '1.5rem';
  }
  return tokens;
}

export function textSize(size: TextSize): string {
  return TEXT_SIZES[size];
}

/** The text pairs a look must keep at 4.5:1 (tests and the editor's check). */
export function contrastPairs(tokens: Record<string, string>): [string, string, string][] {
  const t = (name: string) => tokens[name] as string;
  return [
    ['text / bg', t('--color-text'), t('--color-bg')],
    ['text / surface', t('--color-text'), t('--color-surface')],
    ['text / sunken', t('--color-text'), t('--color-surface-sunken')],
    ['muted / bg', t('--color-text-muted'), t('--color-bg')],
    ['muted / surface', t('--color-text-muted'), t('--color-surface')],
    ['accent lettering', t('--color-accent-contrast'), t('--color-accent')],
    ['accent text / surface', t('--color-accent-text'), t('--color-surface')],
    ['accent text / bg', t('--color-accent-text'), t('--color-bg')],
    ['accent text / soft', t('--color-accent-text'), t('--color-accent-soft')],
    ['neutral text', t('--color-neutral-text'), t('--color-neutral-bg')],
    ['rail text', t('--color-rail-text'), t('--color-rail')],
    ['rail text / active', t('--color-rail-text'), t('--color-rail-active')],
    ['rail muted', t('--color-rail-muted'), t('--color-rail')],
    ['mark lettering', t('--color-on-mint'), t('--color-mint')],
  ];
}

/** The least contrast of a look's text pairs. */
export function weakestPair(tokens: Record<string, string>): number {
  return Math.min(...contrastPairs(tokens).map(([, a, b]) => worst(a, [b])));
}

/** A colour from the palette panel as an accent pair: each shade stands out at 3:1 from
 * the surfaces of its look, so a filled button is seen. */
export function accentPair(colour: string): { light: string; dark: string } {
  const lightSurface = WHITE;
  const darkSurface = (PRESETS[0] as Preset).dark.surface;
  return {
    light:
      contrast(colour, lightSurface) >= 3 ? colour : readable(colour, [lightSurface], 3, BLACK),
    dark: contrast(colour, darkSurface) >= 3 ? colour : readable(colour, [darkSurface], 3, WHITE),
  };
}

/** A new own theme that starts from a ready one. */
export function themeFrom(name: PresetName): Omit<OwnTheme, 'id' | 'name'> {
  const ready = preset(name);
  return {
    base: name,
    accentLight: ready.light.accent,
    accentDark: ready.dark.accent,
    rail: 'base',
    ground: 'base',
    corners: 'soft',
  };
}

/** A look's design tokens on an element: what is inside draws with them. */
export function lookStyle(look: Look, dark: boolean, corners: Corners = 'soft'): CSSProperties {
  return {
    ...themeTokens(look, dark),
    ...shapeTokens(corners, 'normal'),
    colorScheme: dark ? 'dark' : 'light',
  };
}

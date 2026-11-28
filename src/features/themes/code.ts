/**
 * Theme codes: `theme1:` and the theme as base64url JSON,
 * `{v:1,n,b,a:[light,dark],r,g,c}`. A code comes from a friend, a chat or a forum, so
 * reading takes only known keys, `#rrggbb`, known names and a short plain name; the
 * core checks the theme again when it is saved.
 */
import type { Corners, GroundKind, OwnTheme, PresetName, RailKind } from '../../lib/contracts';

export const CODE_PREFIX = 'theme1:';
export const CODE_MAX = 600;
export const NAME_MAX = 32;

const PRESET_NAMES: readonly PresetName[] = [
  'verstak',
  'almaz',
  'ametist',
  'pustynya',
  'nezer',
  'end',
  'glubiny',
  'tundra',
];
const RAILS: readonly RailKind[] = ['base', 'accent', 'graphite', 'ground'];
const GROUNDS: readonly GroundKind[] = ['base', 'neutral', 'warm', 'cold'];
const CORNERS: readonly Corners[] = ['soft', 'sharp', 'pixel'];
const KEYS = ['v', 'n', 'b', 'a', 'r', 'g', 'c'];
const HEX = /^#[0-9a-f]{6}$/i;
/** Control characters and the invisible ones that turn or hide text (as the core). */
// eslint-disable-next-line no-control-regex
const HIDDEN = /[\u0000-\u001f\u007f-\u009f\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff]/;

/** A theme as a code carries it: everything but the id. */
export type SharedTheme = Omit<OwnTheme, 'id'>;

export type CodeProblem = 'notCode' | 'newer' | 'broken' | 'junk' | 'tooLong';

export type ReadCode = { theme: SharedTheme } | { problem: CodeProblem };

/** A name a theme can carry: trimmed, 1–32 characters, nothing hidden. */
export function nameOk(name: string): boolean {
  const trimmed = name.trim();
  const length = Array.from(trimmed).length;
  return length > 0 && length <= NAME_MAX && !HIDDEN.test(trimmed);
}

export function encodeTheme(theme: SharedTheme): string {
  const json = JSON.stringify({
    v: 1,
    n: theme.name.trim(),
    b: theme.base,
    a: [theme.accentLight.toLowerCase(), theme.accentDark.toLowerCase()],
    r: theme.rail,
    g: theme.ground,
    c: theme.corners,
  });
  let binary = '';
  for (const byte of new TextEncoder().encode(json)) binary += String.fromCharCode(byte);
  const base64 = btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
  return `${CODE_PREFIX}${base64}`;
}

export function decodeTheme(text: string): ReadCode {
  const code = text.trim();
  if (code.length > CODE_MAX) return { problem: 'tooLong' };
  const head = /^theme(\d{1,6}):/.exec(code);
  if (head === null) return { problem: 'notCode' };
  const version = Number(head[1]);
  if (version > 1) return { problem: 'newer' };
  if (version !== 1 || head[1] !== '1') return { problem: 'notCode' };

  const body = code.slice(head[0].length);
  if (!/^[A-Za-z0-9_-]+$/.test(body)) return { problem: 'broken' };
  let data: unknown;
  try {
    const base64 = body.replace(/-/g, '+').replace(/_/g, '/');
    const binary = atob(base64 + '==='.slice((base64.length + 3) % 4));
    const bytes = Uint8Array.from(binary, (ch) => ch.charCodeAt(0));
    data = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
  } catch {
    return { problem: 'broken' };
  }
  const theme = sharedTheme(data);
  return theme === null ? { problem: 'junk' } : { theme };
}

function sharedTheme(data: unknown): SharedTheme | null {
  if (data === null || typeof data !== 'object' || Array.isArray(data)) return null;
  const record = data as Record<string, unknown>;
  const keys = Object.keys(record);
  if (keys.length !== KEYS.length || !keys.every((key) => KEYS.includes(key))) return null;
  const { v, n, b, a, r, g, c } = record;
  if (v !== 1) return null;
  if (typeof n !== 'string' || !nameOk(n)) return null;
  if (!oneOf(PRESET_NAMES, b) || !oneOf(RAILS, r) || !oneOf(GROUNDS, g) || !oneOf(CORNERS, c)) {
    return null;
  }
  if (!Array.isArray(a) || a.length !== 2) return null;
  const [light, dark] = a as unknown[];
  if (typeof light !== 'string' || typeof dark !== 'string') return null;
  if (!HEX.test(light) || !HEX.test(dark)) return null;
  return {
    name: n.trim(),
    base: b,
    accentLight: light.toLowerCase(),
    accentDark: dark.toLowerCase(),
    rail: r,
    ground: g,
    corners: c,
  };
}

function oneOf<T extends string>(values: readonly T[], value: unknown): value is T {
  return typeof value === 'string' && (values as readonly string[]).includes(value);
}

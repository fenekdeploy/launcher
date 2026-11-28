/** The colours offered for an installation icon's ground. */

/** A colour as the core keeps it: `#rrggbb`. */
const HEX = /^#[0-9a-f]{6}$/;

function hex(n: number): string {
  return Math.round(n * 255)
    .toString(16)
    .padStart(2, '0');
}

/** HSL (degrees, 0–1, 0–1) as `#rrggbb`. */
export function hslHex(h: number, s: number, l: number): string {
  const a = s * Math.min(l, 1 - l);
  const f = (n: number) => {
    const k = (n + h / 30) % 12;
    return l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
  };
  return `#${hex(f(0))}${hex(f(8))}${hex(f(4))}`;
}

/** `#rrggbb` as HSL (degrees, 0–1, 0–1); a grey keeps hue 0. */
export function hexHsl(colour: string): [number, number, number] {
  const n = Number.parseInt(colour.slice(1), 16);
  const r = ((n >> 16) & 255) / 255;
  const g = ((n >> 8) & 255) / 255;
  const b = (n & 255) / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  const d = max - min;
  if (d === 0) return [0, 0, l];
  const s = d / (1 - Math.abs(2 * l - 1));
  const h = max === r ? ((g - b) / d) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [(h * 60 + 360) % 360, Math.min(1, s), l];
}

/** A typed colour as `#rrggbb`, or null; `#rgb` and a missing `#` are taken too. */
export function readHex(text: string): string | null {
  let value = text.trim().toLowerCase();
  if (!value.startsWith('#')) value = `#${value}`;
  if (/^#[0-9a-f]{3}$/.test(value)) {
    value = `#${value
      .slice(1)
      .split('')
      .map((c) => c + c)
      .join('')}`;
  }
  return HEX.test(value) ? value : null;
}

/** Hues in columns, from pale to deep in rows, with greys in the last column. */
const HUES = [0, 22, 42, 75, 120, 160, 190, 215, 250, 285, 325];
const TONES: readonly [number, number][] = [
  [0.55, 0.93],
  [0.5, 0.85],
  [0.45, 0.74],
  [0.4, 0.6],
  [0.5, 0.45],
  [0.55, 0.32],
];
const GREYS = [0.96, 0.86, 0.7, 0.5, 0.35, 0.2];
export const COLUMNS = HUES.length + 1;
export const COLOURS: readonly string[] = TONES.flatMap(([s, l], row) => [
  ...HUES.map((h) => hslHex(h, s, l)),
  hslHex(0, 0, GREYS[row] ?? 0.5),
]);

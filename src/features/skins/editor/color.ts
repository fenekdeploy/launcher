// Colour for the editor's picker: hue, saturation and value, and our own sets.
import { type Rgba, parseHex } from './picture';

export interface Hsv {
  /** 0–360. */
  h: number;
  /** 0–1. */
  s: number;
  v: number;
}

export function hsvOf(c: Rgba): Hsv {
  const r = c.r / 255;
  const g = c.g / 255;
  const b = c.b / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const d = max - min;
  let h = 0;
  if (d > 0) {
    if (max === r) h = 60 * (((g - b) / d) % 6);
    else if (max === g) h = 60 * ((b - r) / d + 2);
    else h = 60 * ((r - g) / d + 4);
  }
  if (h < 0) h += 360;
  return { h, s: max === 0 ? 0 : d / max, v: max };
}

export function rgbOf(hsv: Hsv, a = 255): Rgba {
  const h = (((hsv.h % 360) + 360) % 360) / 60;
  const s = Math.min(1, Math.max(0, hsv.s));
  const v = Math.min(1, Math.max(0, hsv.v));
  const c = v * s;
  const x = c * (1 - Math.abs((h % 2) - 1));
  const m = v - c;
  const [r, g, b] =
    h < 1
      ? [c, x, 0]
      : h < 2
        ? [x, c, 0]
        : h < 3
          ? [0, c, x]
          : h < 4
            ? [0, x, c]
            : h < 5
              ? [x, 0, c]
              : [c, 0, x];
  const to = (n: number) => Math.round((n + m) * 255);
  return { r: to(r), g: to(g), b: to(b), a };
}

export const COLOR_SETS = ['skin', 'hair', 'metal', 'cloth', 'wood'] as const;
export type ColorSet = (typeof COLOR_SETS)[number];

/** Our own sets, six shades each from light to dark. */
const SETS: Record<ColorSet, readonly string[]> = {
  skin: ['#f6d7bd', '#e8b996', '#c99572', '#a8714f', '#7d4f35', '#4f3122'],
  hair: ['#f2d675', '#c98a3c', '#8a4d24', '#4a2f1d', '#2a201b', '#c4c4c4'],
  metal: ['#f2f3f5', '#c7ccd3', '#9aa2ad', '#6d7682', '#454c56', '#d6b04a'],
  cloth: ['#c0392b', '#2e86c1', '#27ae60', '#8e44ad', '#f1c40f', '#2c3e50'],
  wood: ['#d9b27c', '#b8874f', '#946437', '#704823', '#4f3218', '#33200f'],
};

export function setColors(set: ColorSet): Rgba[] {
  return SETS[set].map((hex) => parseHex(hex) ?? { r: 0, g: 0, b: 0, a: 255 });
}

export const RECENT_MAX = 16;

/** The recent colours with this one first, each once. */
export function withRecent(recent: readonly Rgba[], color: Rgba): Rgba[] {
  const same = (a: Rgba) =>
    a.r === color.r && a.g === color.g && a.b === color.b && a.a === color.a;
  return [color, ...recent.filter((c) => !same(c))].slice(0, RECENT_MAX);
}

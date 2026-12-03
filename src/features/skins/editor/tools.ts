// The editor's first tools: pencil, eraser, fill, eyedropper and the colours of a
// skin. Each paints through a Step, so one stroke or fill is one undo. In glow mode
// they paint a pixel's glow level and leave its colour.
import { type Layer, type Layout, type PartName } from './layout';
import { type Picture, type Rgba, type Step, distance, pack, unpack } from './picture';

/** What a tool may touch: the layers chosen and the parts not hidden. */
export interface Target {
  layers: readonly Layer[];
  hidden: readonly PartName[];
}

export const BRUSH_SIZES = [1, 2, 3, 4] as const;
export const TOLERANCE_MAX = 255;

export type FillScope = 'face' | 'part' | 'all';

/** What a tool puts on a pixel: a colour, nothing (the eraser), or a glow level (0
 * turns the glow off and leaves the colour). */
export type Ink = Rgba | null | { glow: number };

function isGlow(ink: Ink): ink is { glow: number } {
  return ink !== null && 'glow' in ink;
}

/** Whether a tool may change this pixel. */
export function allowed(layout: Layout, target: Target, x: number, y: number): boolean {
  const place = layout.at(x, y);
  if (place === null) return false;
  return target.layers.includes(place.face.layer) && !target.hidden.includes(place.face.part);
}

/** The base layer is never see-through in the game: a colour put there is opaque. */
function wordFor(layout: Layout, x: number, y: number, color: Rgba): number {
  const place = layout.at(x, y);
  if (place?.face.layer === 'base') return pack({ ...color, a: 255 });
  return pack(color);
}

function paint(
  step: Step,
  layout: Layout,
  target: Target,
  x: number,
  y: number,
  ink: Ink,
  mirror: boolean,
) {
  const pixels = layout.size * layout.size;
  const put = (px: number, py: number) => {
    if (!allowed(layout, target, px, py)) return;
    const index = py * layout.size + px;
    if (isGlow(ink)) {
      step.set(pixels + index, ink.glow);
      return;
    }
    step.set(index, ink === null ? 0 : wordFor(layout, px, py, ink));
    // A pixel erased glows no more.
    if (ink === null) step.set(pixels + index, 0);
  };
  put(x, y);
  if (mirror) {
    const other = layout.mirror(x, y);
    if (other !== null) put(other[0], other[1]);
  }
}

/** A square brush of 1–4 pixels around a point; `ink` null erases to transparent
 * (on the base layer that is the hole the game shows black: the checks say so). */
export function brush(
  step: Step,
  layout: Layout,
  target: Target,
  x: number,
  y: number,
  size: number,
  ink: Ink,
  mirror: boolean,
) {
  const n = Math.min(Math.max(Math.trunc(size), 1), 4);
  const from = -Math.floor((n - 1) / 2);
  for (let dy = from; dy < from + n; dy++) {
    for (let dx = from; dx < from + n; dx++)
      paint(step, layout, target, x + dx, y + dy, ink, mirror);
  }
}

/** The points of a straight line, both ends included (for strokes between two moves
 * of the pointer, so a quick stroke leaves no gaps). */
export function line(x0: number, y0: number, x1: number, y1: number): [number, number][] {
  const out: [number, number][] = [];
  let x = Math.trunc(x0);
  let y = Math.trunc(y0);
  const tx = Math.trunc(x1);
  const ty = Math.trunc(y1);
  const dx = Math.abs(tx - x);
  const dy = -Math.abs(ty - y);
  const sx = x < tx ? 1 : -1;
  const sy = y < ty ? 1 : -1;
  let err = dx + dy;
  for (let guard = 0; guard < 4096; guard++) {
    out.push([x, y]);
    if (x === tx && y === ty) break;
    const e2 = 2 * err;
    if (e2 >= dy) {
      err += dy;
      x += sx;
    }
    if (e2 <= dx) {
      err += dx;
      y += sy;
    }
  }
  return out;
}

/** Fills from a pixel: the touching pixels of its face, every pixel of its part, or
 * every pixel the tools may touch, that are within `tolerance` of its colour (in glow
 * mode too: the glow fills a patch of one colour). */
export function fill(
  step: Step,
  picture: Picture,
  layout: Layout,
  target: Target,
  x: number,
  y: number,
  ink: Ink,
  scope: FillScope,
  tolerance: number,
  mirror: boolean,
) {
  const start = layout.at(x, y);
  if (start === null || !allowed(layout, target, x, y)) return;
  const size = layout.size;
  const from = picture.word(y * size + x);
  const tol = Math.min(Math.max(Math.trunc(tolerance), 0), TOLERANCE_MAX);
  const near = (index: number) => distance(picture.word(index), from) <= tol;
  const chosen: number[] = [];
  if (scope === 'face') {
    const f = start.face;
    const seen = new Uint8Array(size * size);
    const queue = [y * size + x];
    seen[y * size + x] = 1;
    while (queue.length > 0) {
      const index = queue.pop() ?? 0;
      if (!near(index)) continue;
      chosen.push(index);
      const px = index % size;
      const py = Math.floor(index / size);
      for (const [nx, ny] of [
        [px + 1, py],
        [px - 1, py],
        [px, py + 1],
        [px, py - 1],
      ] as const) {
        if (nx < f.x || ny < f.y || nx >= f.x + f.w || ny >= f.y + f.h) continue;
        const ni = ny * size + nx;
        if (seen[ni] === 1) continue;
        seen[ni] = 1;
        queue.push(ni);
      }
    }
  } else {
    const pixels =
      scope === 'part'
        ? layout.pixelsOf(start.face.part, start.face.layer)
        : target.layers.flatMap((layer) => layout.layerPixels(layer));
    for (const index of pixels) if (near(index)) chosen.push(index);
  }
  // Pixels are compared as they were before the fill: chosen first, painted after.
  for (const index of chosen) {
    paint(step, layout, target, index % size, Math.floor(index / size), ink, mirror);
  }
}

/** The colour under a pixel (the eyedropper). */
export function pick(picture: Picture, x: number, y: number): Rgba | null {
  if (!Number.isInteger(x) || !Number.isInteger(y) || x < 0 || y < 0) return null;
  if (x >= picture.size || y >= picture.size) return null;
  return picture.get(y * picture.size + x);
}

/** A pixel's glow level (the eyedropper in glow mode), or null outside the picture. */
export function pickGlow(picture: Picture, x: number, y: number): number | null {
  if (!Number.isInteger(x) || !Number.isInteger(y) || x < 0 || y < 0) return null;
  if (x >= picture.size || y >= picture.size) return null;
  return picture.level(y * picture.size + x);
}

/** How many pixels a player sees glow: on the skin's faces, not see-through. */
export function glowCount(picture: Picture, layout: Layout): number {
  let n = 0;
  for (const layer of ['base', 'outer'] as const) {
    for (const index of layout.layerPixels(layer)) {
      if (picture.level(index) > 0 && picture.alpha(index) > 0) n++;
    }
  }
  return n;
}

/** Turns every pixel's glow off. */
export function clearGlow(step: Step, picture: Picture) {
  const n = picture.pixels;
  for (let i = 0; i < n; i++) if (picture.level(i) > 0) step.set(n + i, 0);
}

/** The colours a skin is painted with, most used first (seen pixels only). */
export function skinColors(picture: Picture, layout: Layout, limit = 24): Rgba[] {
  const counts = new Map<number, number>();
  for (const layer of ['base', 'outer'] as const) {
    for (const index of layout.layerPixels(layer)) {
      const word = picture.word(index);
      if (word >>> 24 === 0) continue;
      counts.set(word, (counts.get(word) ?? 0) + 1);
    }
  }
  return [...counts.entries()]
    .sort((a, b) => b[1] - a[1] || a[0] - b[0])
    .slice(0, Math.max(0, limit))
    .map(([word]) => unpack(word));
}

/** Changes one colour to another on every face of the skin (a double press on one of
 * its colours): hidden parts too, so the whole skin is recoloured. */
export function replaceColor(step: Step, picture: Picture, layout: Layout, from: Rgba, to: Rgba) {
  const word = pack(from);
  const all: Target = { layers: ['base', 'outer'], hidden: [] };
  for (const layer of ['base', 'outer'] as const) {
    for (const index of layout.layerPixels(layer)) {
      if (picture.word(index) !== word) continue;
      paint(step, layout, all, index % layout.size, Math.floor(index / layout.size), to, false);
    }
  }
}

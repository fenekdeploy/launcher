// A picked skin or cape made into one the game and skins.lapi.sh take, instead of
// refusing it: the size, empty margins, OptiFine capes, a leftover
// piece under the frames, holes in the base layer and a solid second layer. Pure
// work on pixels, the same in the launcher and on the site (fixFile.ts decodes and
// encodes); the core and the service still check what comes out.
import type { SkinKind } from '../../lib/contracts';

/** Pixels as the canvas gives them: RGBA, rows top to bottom. */
export interface Pixels {
  width: number;
  height: number;
  data: Uint8ClampedArray;
}

/** What was changed, for the screen to say. Sizes are `w×h`. */
export type FixNote =
  | { kind: 'converted'; format: 'jpeg' | 'webp' | 'bmp' }
  | { kind: 'cropped'; from: string; to: string }
  | { kind: 'scaled'; from: string; to: string }
  | { kind: 'capeCanvas'; from: string; to: string }
  | { kind: 'leftover'; from: string; to: string }
  | { kind: 'holes'; count: number }
  | { kind: 'solidLayer' }
  | { kind: 'glowLost' }
  | { kind: 'compressed' };

/** Why it still cannot be taken. */
export type FixRefusal = 'bad_size' | 'too_large' | 'looks_like_cape' | 'looks_like_skin';

export type FixResult =
  | { ok: true; pixels: Pixels; notes: FixNote[]; changed: boolean }
  | { ok: false; refusal: FixRefusal };

/** Frame widths the service takes. */
export const FIX_WIDTHS = [64, 128, 256, 512] as const;
export const FIX_MAX_FRAMES = 32;
/** No picture larger than this is read, whatever its shape (the service's bound). */
export const FIX_MAX_PIXELS = 16_777_216;

const size = (width: number, height: number) => `${String(width)}×${String(height)}`;

/** Frames of a picture of this size, if the service takes it as it is. */
export function framesOf(kind: SkinKind, width: number, height: number): number | null {
  if (!(FIX_WIDTHS as readonly number[]).includes(width)) return null;
  if (width * height > FIX_MAX_PIXELS) return null;
  // The layout before 1.8 is one frame alone.
  if (kind === 'skin' && height * 2 === width) return 1;
  const frame = kind === 'skin' ? width : width / 2;
  if (height === 0 || height % frame !== 0) return null;
  const frames = height / frame;
  return frames <= FIX_MAX_FRAMES ? frames : null;
}

function blank(width: number, height: number): Pixels {
  return { width, height, data: new Uint8ClampedArray(width * height * 4) };
}

/** A part of `from` at (x, y), `width`×`height`, on a new transparent picture of
 * `canvasW`×`canvasH` at its corner. */
function copied(
  from: Pixels,
  width: number,
  height: number,
  canvasW = width,
  canvasH = height,
): Pixels {
  const out = blank(canvasW, canvasH);
  const w = Math.min(width, from.width, canvasW);
  const h = Math.min(height, from.height, canvasH);
  for (let y = 0; y < h; y++) {
    const start = y * from.width * 4;
    out.data.set(from.data.subarray(start, start + w * 4), y * canvasW * 4);
  }
  return out;
}

/** Nearest pixel at each new pixel's centre: a picture drawn in big squares
 * comes back exactly, any other keeps its pixels' own colours. */
function resampled(from: Pixels, width: number, height: number): Pixels {
  const out = blank(width, height);
  for (let y = 0; y < height; y++) {
    const sy = Math.min(from.height - 1, Math.floor(((y + 0.5) * from.height) / height));
    for (let x = 0; x < width; x++) {
      const sx = Math.min(from.width - 1, Math.floor(((x + 0.5) * from.width) / width));
      const s = (sy * from.width + sx) * 4;
      out.data.set(from.data.subarray(s, s + 4), (y * width + x) * 4);
    }
  }
  return out;
}

/** The largest k for which the picture is k×k squares of one colour each and stays
 * at least 64 wide; 1 when it is not drawn that way. */
function blockSize(p: Pixels): number {
  const same = (a: number, b: number) =>
    p.data[a] === p.data[b] &&
    p.data[a + 1] === p.data[b + 1] &&
    p.data[a + 2] === p.data[b + 2] &&
    p.data[a + 3] === p.data[b + 3];
  for (let k = Math.floor(p.width / 64); k > 1; k--) {
    if (p.width % k !== 0 || p.height % k !== 0) continue;
    let squares = true;
    rows: for (let y = 0; y < p.height; y++) {
      const top = (y - (y % k)) * p.width;
      for (let x = 0; x < p.width; x++) {
        if (!same((y * p.width + x) * 4, (top + x - (x % k)) * 4)) {
          squares = false;
          break rows;
        }
      }
    }
    if (squares) return k;
  }
  return 1;
}

/** The right and bottom edges of what is drawn (exclusive), or null when nothing is. */
function drawnEdges(p: Pixels): { right: number; bottom: number } | null {
  let right = 0;
  let bottom = 0;
  for (let y = 0; y < p.height; y++) {
    for (let x = 0; x < p.width; x++) {
      if ((p.data[(y * p.width + x) * 4 + 3] ?? 0) === 0) continue;
      if (x + 1 > right) right = x + 1;
      bottom = y + 1;
    }
  }
  return bottom === 0 ? null : { right, bottom };
}

/** Pixels drawn in a rectangle. */
function drawnIn(p: Pixels, x0: number, y0: number, w: number, h: number): number {
  let n = 0;
  for (let y = Math.max(0, y0); y < Math.min(p.height, y0 + h); y++) {
    for (let x = Math.max(0, x0); x < Math.min(p.width, x0 + w); x++) {
      if ((p.data[(y * p.width + x) * 4 + 3] ?? 0) !== 0) n++;
    }
  }
  return n;
}

/** How far a channel may be from the background's and still be it (a JPEG's noise). */
const BACKGROUND_NOISE = 32;

/** Pixels in a rectangle of the first cape frame that something is drawn on. Without
 * any transparency the frame lies on a background, the colour of its corner. */
function capeDrawnIn(p: Pixels, x0: number, y0: number, w: number, h: number): number {
  const end = (p.width / 2) * p.width * 4;
  for (let i = 3; i < end; i += 4) if (p.data[i] === 0) return drawnIn(p, x0, y0, w, h);
  const corner = end - 4;
  const differs = (i: number, channel: number) =>
    Math.abs((p.data[i + channel] ?? 0) - (p.data[corner + channel] ?? 0)) > BACKGROUND_NOISE;
  let n = 0;
  for (let y = y0; y < y0 + h; y++) {
    for (let x = x0; x < x0 + w; x++) {
      const i = (y * p.width + x) * 4;
      if (differs(i, 0) || differs(i, 1) || differs(i, 2)) n++;
    }
  }
  return n;
}

/** Whether a frame's shape is right for the kind, whatever its width. */
function rightShape(kind: SkinKind, width: number, height: number): boolean {
  if (width < 1 || height < 1) return false;
  if (kind === 'skin' && height * 2 === width) return true;
  const frame = kind === 'skin' ? width : width / 2;
  if (!Number.isInteger(frame) || height % frame !== 0) return false;
  const frames = height / frame;
  return frames >= 1 && frames <= FIX_MAX_FRAMES;
}

/** The size and frames: a picture of a size the service takes, or why not. */
function reshaped(
  kind: SkinKind,
  start: Pixels,
  notes: FixNote[],
): { pixels: Pixels } | { refusal: FixRefusal } {
  let p = start;
  const { width: W, height: H } = start;
  if (framesOf(kind, W, H) !== null) return { pixels: p };

  // A skin given as a cape: square, drawn below the cape's half.
  if (kind === 'cape' && W === H && drawnIn(p, 0, Math.floor(H / 2), W, H) > 0) {
    return { refusal: 'looks_like_skin' };
  }

  // An OptiFine cape (46×22 and its HD sizes) or the cape part alone (22×17) goes
  // on the 64×32 canvas at its corner, at the same scale.
  if (kind === 'cape') {
    for (const [cw, ch] of [
      [46, 22],
      [22, 17],
    ] as const) {
      const k = W / cw;
      if (Number.isInteger(k) && k >= 1 && H === ch * k) {
        // The larger canvas is held to the same bound as the file.
        if (64 * k * 32 * k > FIX_MAX_PIXELS) return { refusal: 'too_large' };
        p = copied(p, W, H, 64 * k, 32 * k);
        notes.push({ kind: 'capeCanvas', from: size(W, H), to: size(p.width, p.height) });
        break;
      }
    }
  }

  // Empty space to the right or below: the picture is at the corner of a larger
  // canvas. The smallest size the service takes that holds all of it.
  if (framesOf(kind, p.width, p.height) === null) {
    const edges = drawnEdges(p);
    if (edges === null) return { refusal: 'bad_size' };
    found: for (const s of FIX_WIDTHS) {
      const heights = kind === 'cape' ? [s / 2] : edges.bottom <= s / 2 ? [s / 2, s] : [s];
      for (const h of heights) {
        if (s > p.width || h > p.height || edges.right > s || edges.bottom > h) continue;
        if (s === p.width && h === p.height) continue;
        const from = size(p.width, p.height);
        p = copied(p, s, h);
        notes.push({ kind: 'cropped', from, to: size(s, h) });
        break found;
      }
    }
  }

  // Frames with a leftover piece under them: the piece goes.
  if (framesOf(kind, p.width, p.height) === null && !rightShape(kind, p.width, p.height)) {
    const frame = kind === 'skin' ? p.width : p.width / 2;
    const whole = Number.isInteger(frame) ? Math.floor(p.height / frame) : 0;
    if (whole >= 1 && whole <= FIX_MAX_FRAMES && p.height - whole * frame < frame) {
      const from = size(p.width, p.height);
      p = copied(p, p.width, whole * frame);
      notes.push({ kind: 'leftover', from, to: size(p.width, p.height) });
    }
  }

  // The right shape at another width (an upscaled 640×640, a 96 or 1024 one): the
  // nearest width the service takes, the largest not above it.
  if (framesOf(kind, p.width, p.height) === null && rightShape(kind, p.width, p.height)) {
    // Drawn in k×k squares (a skin saved larger): back to its own pixels exactly.
    const k = blockSize(p);
    if (k > 1) {
      const from = size(p.width, p.height);
      p = resampled(p, p.width / k, p.height / k);
      notes.push({ kind: 'scaled', from, to: size(p.width, p.height) });
    }
  }
  if (framesOf(kind, p.width, p.height) === null && rightShape(kind, p.width, p.height)) {
    // Never up: a picture smaller than 64 is not a skin drawn larger.
    const below = FIX_WIDTHS.filter((w) => w <= p.width);
    const to = below.length > 0 ? (below[below.length - 1] ?? null) : null;
    if (to !== null) {
      const height = Math.round((p.height * to) / p.width);
      // Scaled twice (its squares, then the width) is one note, from the file's size.
      const before = notes[notes.length - 1];
      const from = before?.kind === 'scaled' ? before.from : size(p.width, p.height);
      if (before?.kind === 'scaled') notes.pop();
      p = resampled(p, to, height);
      notes.push({ kind: 'scaled', from, to: size(to, height) });
    }
  }

  if (framesOf(kind, p.width, p.height) === null) return { refusal: 'bad_size' };
  return { pixels: p };
}

/** A box of the 64-wide layout: corner, width, height and depth. */
type Box = readonly [u: number, v: number, w: number, h: number, d: number];

/** The six faces of a box: x, y, width, height on the 64-wide layout. */
function faces([u, v, w, h, d]: Box): [number, number, number, number][] {
  return [
    [u + d, v, w, d],
    [u + d + w, v, w, d],
    [u, v + d, d, h],
    [u + d, v + d, w, h],
    [u + d + w, v + d, d, h],
    [u + 2 * d + w, v + d, w, h],
  ];
}

function baseBoxes(slim: boolean, legacy: boolean): Box[] {
  const a = slim ? 3 : 4;
  const boxes: Box[] = [
    [0, 0, 8, 8, 8],
    [16, 16, 8, 12, 4],
    [40, 16, a, 12, 4],
    [0, 16, 4, 12, 4],
  ];
  if (!legacy) boxes.push([32, 48, a, 12, 4], [16, 48, 4, 12, 4]);
  return boxes;
}

function overlayBoxes(slim: boolean): Box[] {
  const a = slim ? 3 : 4;
  return [
    [32, 0, 8, 8, 8],
    [16, 32, 8, 12, 4],
    [40, 32, a, 12, 4],
    [0, 32, 4, 12, 4],
    [48, 48, a, 12, 4],
    [0, 48, 4, 12, 4],
  ];
}

/** Whether a 64-wide skin frame has slim arms: the strips a classic arm fills and a
 * slim one leaves empty are transparent (textures.ts looksSlim, on pixels). */
export function slimArms(p: Pixels, top = 0): boolean {
  if (p.width < 64) return false;
  const k = p.width / 64;
  const empty = (x: number, y: number, w: number, h: number) => {
    for (let yy = y * k; yy < (y + h) * k; yy++) {
      for (let xx = x * k; xx < (x + w) * k; xx++) {
        if ((p.data[((top + yy) * p.width + xx) * 4 + 3] ?? 0) === 0) return true;
      }
    }
    return false;
  };
  return empty(50, 16, 2, 4) || empty(54, 20, 2, 12) || empty(42, 48, 2, 4) || empty(46, 52, 2, 12);
}

/** Fills the base layer's transparent pixels in one frame with the nearest drawn
 * colour of the same face: the game shows them opaque, black where the file has
 * nothing. A face with nothing drawn stays as it is. Returns the pixels filled. */
function fillHoles(p: Pixels, top: number, legacy: boolean, slim: boolean): number {
  const k = p.width / 64;
  let filled = 0;
  for (const box of baseBoxes(slim, legacy)) {
    for (const [fx, fy, fw, fh] of faces(box)) {
      const x0 = fx * k;
      const y0 = top + fy * k;
      const w = fw * k;
      const h = fh * k;
      const at = (x: number, y: number) => ((y0 + y) * p.width + x0 + x) * 4;
      const queue: number[] = [];
      const seen = new Uint8Array(w * h);
      for (let y = 0; y < h; y++) {
        for (let x = 0; x < w; x++) {
          if ((p.data[at(x, y) + 3] ?? 0) !== 0) {
            seen[y * w + x] = 1;
            queue.push(y * w + x);
          }
        }
      }
      if (queue.length === 0 || queue.length === w * h) continue;
      for (let i = 0; i < queue.length; i++) {
        const cell = queue[i] ?? 0;
        const x = cell % w;
        const y = (cell - x) / w;
        const from = at(x, y);
        for (const [dx, dy] of [
          [1, 0],
          [-1, 0],
          [0, 1],
          [0, -1],
        ] as const) {
          const nx = x + dx;
          const ny = y + dy;
          if (nx < 0 || ny < 0 || nx >= w || ny >= h || seen[ny * w + nx] === 1) continue;
          seen[ny * w + nx] = 1;
          const to = at(nx, ny);
          p.data[to] = p.data[from] ?? 0;
          p.data[to + 1] = p.data[from + 1] ?? 0;
          p.data[to + 2] = p.data[from + 2] ?? 0;
          p.data[to + 3] = 255;
          filled++;
          queue.push(ny * w + nx);
        }
      }
    }
  }
  return filled;
}

/** Clears the whole second layer of a frame with no transparent pixel at all (a JPEG,
 * or a picture saved without transparency): there every second-layer box would
 * cover the figure, with the background it was saved on. */
function clearOpaqueLayer(p: Pixels, top: number, slim: boolean): boolean {
  const end = (top + p.width) * p.width * 4;
  for (let i = top * p.width * 4 + 3; i < end; i += 4) if (p.data[i] !== 255) return false;
  const k = p.width / 64;
  for (const box of overlayBoxes(slim)) {
    for (const [x, y, w, h] of faces(box)) {
      for (let yy = top + y * k; yy < top + (y + h) * k; yy++) {
        p.data.fill(0, (yy * p.width + x * k) * 4, (yy * p.width + (x + w) * k) * 4);
      }
    }
  }
  return true;
}

/** Clears a second-layer box drawn whole in one colour (a skin made from an old one
 * often has its hat area filled): in the game it would cover the part with that
 * colour. Returns whether any box was cleared. */
function clearSolidLayer(p: Pixels, top: number, slim: boolean): boolean {
  const k = p.width / 64;
  let cleared = false;
  for (const box of overlayBoxes(slim)) {
    const rects = faces(box).map(([x, y, w, h]) => [x * k, top + y * k, w * k, h * k] as const);
    let first: number | null = null;
    let solid = true;
    check: for (const [x0, y0, w, h] of rects) {
      for (let y = y0; y < y0 + h; y++) {
        for (let x = x0; x < x0 + w; x++) {
          const i = (y * p.width + x) * 4;
          if ((p.data[i + 3] ?? 0) !== 255) {
            solid = false;
            break check;
          }
          const color =
            ((p.data[i] ?? 0) << 16) | ((p.data[i + 1] ?? 0) << 8) | (p.data[i + 2] ?? 0);
          if (first === null) first = color;
          else if (color !== first) {
            solid = false;
            break check;
          }
        }
      }
    }
    if (!solid || first === null) continue;
    for (const [x0, y0, w, h] of rects) {
      for (let y = y0; y < y0 + h; y++)
        p.data.fill(0, (y * p.width + x0) * 4, (y * p.width + x0 + w) * 4);
    }
    cleared = true;
  }
  return cleared;
}

/** Areas of the 64-wide layout no part of the figure uses: x, y, width, height. */
const UNUSED: Record<
  'skin' | 'legacy' | 'cape',
  readonly (readonly [number, number, number, number])[]
> = {
  skin: [
    [0, 0, 8, 8],
    [24, 0, 16, 8],
    [56, 0, 8, 8],
    [0, 16, 4, 4],
    [12, 16, 8, 4],
    [36, 16, 8, 4],
    [52, 16, 4, 4],
    [56, 16, 8, 32],
    [0, 32, 4, 4],
    [12, 32, 8, 4],
    [36, 32, 8, 4],
    [52, 32, 4, 4],
    [0, 48, 4, 4],
    [12, 48, 8, 4],
    [28, 48, 8, 4],
    [44, 48, 8, 4],
    [60, 48, 4, 4],
  ],
  legacy: [
    [0, 0, 8, 8],
    [24, 0, 16, 8],
    [56, 0, 8, 8],
    [0, 16, 4, 4],
    [12, 16, 8, 4],
    [36, 16, 8, 4],
    [52, 16, 4, 4],
    [56, 16, 8, 16],
  ],
  cape: [
    [46, 0, 18, 32],
    [0, 22, 46, 10],
  ],
};

/** Whether a picture made to fit looks like a photo or any picture but a skin or
 * cape: the places no part uses are drawn nearly whole, in many colours (an old
 * skin may fill them, but with one colour). */
function notATexture(kind: SkinKind, p: Pixels): boolean {
  const k = p.width / 64;
  const areas = UNUSED[kind === 'cape' ? 'cape' : p.height * 2 === p.width ? 'legacy' : 'skin'];
  let total = 0;
  let drawn = 0;
  const colors = new Set<number>();
  for (const [x, y, w, h] of areas) {
    for (let yy = y * k; yy < (y + h) * k; yy++) {
      for (let xx = x * k; xx < (x + w) * k; xx++) {
        total++;
        const i = (yy * p.width + xx) * 4;
        if ((p.data[i + 3] ?? 0) === 0) continue;
        drawn++;
        if (colors.size <= 16) {
          colors.add(((p.data[i] ?? 0) << 16) | ((p.data[i + 1] ?? 0) << 8) | (p.data[i + 2] ?? 0));
        }
      }
    }
  }
  return drawn >= total * 0.9 && colors.size > 16;
}

/** Makes a picked picture one the service takes, saying what changed; `slim` is the
 * arms the player chose, or null to read them from the picture. */
export function fixTexture(
  kind: SkinKind,
  picture: Pixels,
  slim: boolean | null = null,
): FixResult {
  if (
    !Number.isInteger(picture.width) ||
    !Number.isInteger(picture.height) ||
    picture.width < 1 ||
    picture.height < 1 ||
    picture.width * picture.height > FIX_MAX_PIXELS ||
    picture.data.length !== picture.width * picture.height * 4
  ) {
    return { ok: false, refusal: 'too_large' };
  }
  const notes: FixNote[] = [];
  const shaped = reshaped(kind, picture, notes);
  if ('refusal' in shaped) return { ok: false, refusal: shaped.refusal };
  let p = shaped.pixels;
  const frames = framesOf(kind, p.width, p.height) ?? 1;
  // Only what was made to fit is judged: a file of a right size goes on as before.
  if (notes.length > 0 && notATexture(kind, p)) return { ok: false, refusal: 'bad_size' };

  if (kind === 'skin') {
    const legacy = p.height * 2 === p.width;
    // An old-layout skin drawn only where a cape is: it is a cape.
    if (legacy) {
      const k = p.width / 64;
      if (drawnIn(p, 0, 22 * k, p.width, 10 * k) === 0)
        return { ok: false, refusal: 'looks_like_cape' };
    }
    if (p === picture) p = { ...p, data: new Uint8ClampedArray(p.data) };
    let holes = 0;
    let solid = false;
    for (let f = 0; f < frames; f++) {
      const top = f * p.width;
      const arms = slim ?? (!legacy && slimArms(p, top));
      if (!legacy && (clearOpaqueLayer(p, top, arms) || clearSolidLayer(p, top, arms))) {
        solid = true;
      }
      holes += fillHoles(p, top, legacy, arms);
    }
    if (solid) notes.push({ kind: 'solidLayer' });
    if (holes > 0) notes.push({ kind: 'holes', count: holes });
  } else {
    // A skin given as a cape (alone, or a 64×64 one read as two cape frames): its
    // first frame is drawn where a skin's body and legs are.
    const k = p.width / 64;
    if (capeDrawnIn(p, 0, 22 * k, 56 * k, 10 * k) > 64 * k * k) {
      return { ok: false, refusal: 'looks_like_skin' };
    }
  }
  return { ok: true, pixels: p, notes, changed: notes.length > 0 };
}

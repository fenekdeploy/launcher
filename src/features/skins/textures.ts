// What a skin or cape texture holds and how it is laid out. The core
// checks every file; these only draw and read what the player typed.
import type { SkinKind, Wardrobe } from '../../lib/contracts';
import { motionReduced } from '../../lib/theme';

export const FRAME_MS_MIN = 50;
export const FRAME_MS_MAX = 10_000;
/** Duration of a frame the texture does not give. */
export const DEFAULT_FRAME_MS = 100;
export const MAX_FRAMES = 32;

/** A part of a flat view: where it is on a 64-wide texture, where it goes on the
 * figure (in the same pixels), and whether it is drawn mirrored. */
export interface Part {
  sx: number;
  sy: number;
  w: number;
  h: number;
  dx: number;
  dy: number;
  mirror?: boolean;
}

export type Side = 'front' | 'back';

/** One side of a skin on a 16×32 figure: head, body, arms and legs, then the outer
 * layer over them. The old 64×32 layout (and its HD sizes) has no left limbs (the
 * right ones, mirrored) and no outer layer but the hat. From behind, the player's
 * right arm and leg are on the right. */
export function skinParts(slim: boolean, legacy: boolean, side: Side = 'front'): Part[] {
  const arm = slim ? 3 : 4;
  if (side === 'back') {
    // The back face of a box starts two depths and a width after its corner.
    const base: Part[] = [
      { sx: 24, sy: 8, w: 8, h: 8, dx: 4, dy: 0 },
      { sx: 32, sy: 20, w: 8, h: 12, dx: 4, dy: 8 },
      { sx: 48 + arm, sy: 20, w: arm, h: 12, dx: 12, dy: 8 },
      legacy
        ? { sx: 48 + arm, sy: 20, w: arm, h: 12, dx: 4 - arm, dy: 8, mirror: true }
        : { sx: 40 + arm, sy: 52, w: arm, h: 12, dx: 4 - arm, dy: 8 },
      { sx: 12, sy: 20, w: 4, h: 12, dx: 8, dy: 20 },
      legacy
        ? { sx: 12, sy: 20, w: 4, h: 12, dx: 4, dy: 20, mirror: true }
        : { sx: 28, sy: 52, w: 4, h: 12, dx: 4, dy: 20 },
    ];
    const hat: Part = { sx: 56, sy: 8, w: 8, h: 8, dx: 4, dy: 0 };
    if (legacy) return [...base, hat];
    return [
      ...base,
      hat,
      { sx: 32, sy: 36, w: 8, h: 12, dx: 4, dy: 8 },
      { sx: 48 + arm, sy: 36, w: arm, h: 12, dx: 12, dy: 8 },
      { sx: 56 + arm, sy: 52, w: arm, h: 12, dx: 4 - arm, dy: 8 },
      { sx: 12, sy: 36, w: 4, h: 12, dx: 8, dy: 20 },
      { sx: 12, sy: 52, w: 4, h: 12, dx: 4, dy: 20 },
    ];
  }
  const base: Part[] = [
    { sx: 8, sy: 8, w: 8, h: 8, dx: 4, dy: 0 },
    { sx: 20, sy: 20, w: 8, h: 12, dx: 4, dy: 8 },
    { sx: 44, sy: 20, w: arm, h: 12, dx: 4 - arm, dy: 8 },
    legacy
      ? { sx: 44, sy: 20, w: arm, h: 12, dx: 12, dy: 8, mirror: true }
      : { sx: 36, sy: 52, w: arm, h: 12, dx: 12, dy: 8 },
    { sx: 4, sy: 20, w: 4, h: 12, dx: 4, dy: 20 },
    legacy
      ? { sx: 4, sy: 20, w: 4, h: 12, dx: 8, dy: 20, mirror: true }
      : { sx: 20, sy: 52, w: 4, h: 12, dx: 8, dy: 20 },
  ];
  const hat: Part = { sx: 40, sy: 8, w: 8, h: 8, dx: 4, dy: 0 };
  if (legacy) return [...base, hat];
  return [
    ...base,
    hat,
    { sx: 20, sy: 36, w: 8, h: 12, dx: 4, dy: 8 },
    { sx: 44, sy: 36, w: arm, h: 12, dx: 4 - arm, dy: 8 },
    { sx: 52, sy: 52, w: arm, h: 12, dx: 12, dy: 8 },
    { sx: 4, sy: 36, w: 4, h: 12, dx: 4, dy: 20 },
    { sx: 4, sy: 52, w: 4, h: 12, dx: 8, dy: 20 },
  ];
}

/** The outside of a cape on a 10×16 figure, as seen from behind the player. */
export const CAPE_PARTS: readonly Part[] = [{ sx: 1, sy: 1, w: 10, h: 16, dx: 0, dy: 0 }];

/** A texture as the screen shows it: a vertical strip of frames. */
export interface Texture {
  /** The PNG, as a `data:` URL from the core. */
  src: string;
  kind: SkinKind;
  slim: boolean;
  width: number;
  height: number;
  frames: number;
  /** One per frame, one for all, or none (the default). */
  frameMs: readonly number[];
}

/** The old 64×32 skin layout (or its HD sizes): one frame, half as high as wide. */
export function isLegacy(texture: Pick<Texture, 'kind' | 'width' | 'height'>): boolean {
  return texture.kind === 'skin' && texture.height * 2 === texture.width;
}

/** Height of one frame in the strip. */
export function frameHeight(texture: Pick<Texture, 'kind' | 'width' | 'height'>): number {
  return texture.kind === 'skin' && !isLegacy(texture) ? texture.width : texture.width / 2;
}

/** How long each frame shows: one per frame, one for all, or the default. */
export function frameDurations(frames: number, frameMs: readonly number[]): number[] {
  const clamp = (ms: number) =>
    Number.isFinite(ms) ? Math.min(FRAME_MS_MAX, Math.max(FRAME_MS_MIN, ms)) : DEFAULT_FRAME_MS;
  const count = Number.isInteger(frames) ? Math.min(MAX_FRAMES, Math.max(1, frames)) : 1;
  if (frameMs.length === count) return frameMs.map(clamp);
  const one = frameMs.length === 1 ? clamp(frameMs[0] ?? DEFAULT_FRAME_MS) : DEFAULT_FRAME_MS;
  return Array.from({ length: count }, () => one);
}

/** The frame shown at `now`: frames follow the wall clock, as in the game with the
 * mod, so everyone sees the same frame at the same time. */
export function frameAt(durations: readonly number[], now: number): number {
  const total = durations.reduce((sum, ms) => sum + ms, 0);
  if (durations.length < 2 || total <= 0) return 0;
  let t = ((now % total) + total) % total;
  for (let i = 0; i < durations.length; i++) {
    const ms = durations[i] ?? 0;
    if (t < ms) return i;
    t -= ms;
  }
  return 0;
}

/** A frame duration as typed: whole milliseconds within the rule, else null. */
export function parseFrameMs(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d{1,5}$/.test(trimmed)) return null;
  const ms = Number(trimmed);
  return ms >= FRAME_MS_MIN && ms <= FRAME_MS_MAX ? ms : null;
}

/** What the core answered is a wardrobe (both slots present). */
export function isWardrobe(value: unknown): value is Wardrobe {
  return typeof value === 'object' && value !== null && 'skin' in value && 'cape' in value;
}

/** A PNG `data:` URL as the core sends them; anything else is not shown. */
export function isPngDataUrl(value: unknown): value is string {
  return typeof value === 'string' && value.startsWith('data:image/png;base64,');
}

/** Bytes of the file a base64 `data:` URL holds. */
export function dataUrlBytes(url: string): number {
  const comma = url.indexOf(',');
  if (comma < 0) return 0;
  const body = url.length - comma - 1;
  const padding = url.endsWith('==') ? 2 : url.endsWith('=') ? 1 : 0;
  return Math.max(0, Math.floor((body * 3) / 4) - padding);
}

/** The texture's frames, cut from its strip, at the texture's own size. */
export function cutFrames(image: CanvasImageSource, texture: Texture): HTMLCanvasElement[] {
  const height = frameHeight(texture);
  const count = Math.min(MAX_FRAMES, Math.max(1, texture.frames));
  return Array.from({ length: count }, (_, i) => {
    const canvas = document.createElement('canvas');
    canvas.width = texture.width;
    canvas.height = height;
    const context = canvas.getContext('2d');
    if (context !== null) {
      context.imageSmoothingEnabled = false;
      context.drawImage(image, 0, i * height, texture.width, height, 0, 0, texture.width, height);
    }
    return canvas;
  });
}

/** Loads a `data:` URL as an image; rejects when it does not decode. */
export function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => {
      resolve(image);
    };
    image.onerror = () => {
      reject(new Error('The texture does not decode.'));
    };
    image.src = src;
  });
}

/** Whether a skin frame has slim arms: the strips a classic arm fills and a slim one
 * leaves empty are transparent (the same test skin sites use). */
export function looksSlim(frame: HTMLCanvasElement): boolean {
  const context = frame.getContext('2d');
  if (context === null || frame.width < 64 || frame.height !== frame.width) return false;
  const k = frame.width / 64;
  const empty = (x: number, y: number, w: number, h: number) => {
    const data = context.getImageData(x * k, y * k, w * k, h * k).data;
    for (let i = 3; i < data.length; i += 4) if (data[i] === 0) return true;
    return false;
  };
  return empty(50, 16, 2, 4) || empty(54, 20, 2, 12) || empty(42, 48, 2, 4) || empty(46, 52, 2, 12);
}

type Rgb = readonly [number, number, number];

/** Rows of one face of a part, a letter per pixel: `.` leaves it clear. */
const rows = (row: string, count: number): string[] => Array.from({ length: count }, () => row);

/** The fennec of the app icon as a skin: peach fur, a cream muzzle and
 * belly, big teal eyes and leaf ears on the hat layer. */
const FENNEC_COLORS: Record<string, Rgb> = {
  P: [243, 196, 154],
  O: [230, 168, 119],
  C: [253, 239, 216],
  E: [2, 54, 51],
  W: [255, 255, 255],
  M: [192, 80, 74],
  G: [79, 133, 80],
  L: [167, 195, 130],
};

/** Where each picture goes on a 64×64 skin: its left and top and its rows. */
const FENNEC: readonly (readonly [number, number, readonly string[]])[] = (() => {
  const side = [...rows('PPPPPPPP', 5), 'PPPPPPCC', ...rows('PPPPPCCC', 2)];
  const flipped = side.map((row) => row.split('').reverse().join(''));
  const hatSide = ['.......G', ...rows('........', 7)];
  const arm = [...rows('PPPP', 10), ...rows('CCCC', 2)];
  const leg = [...rows('PPPP', 9), ...rows('CCCC', 3)];
  const limbs = (x: number, y: number, front: string[]) =>
    [0, 4, 8, 12].map((dx) => [x + dx, y + 4, front] as const);
  return [
    // Head: top, bottom, right, front, left, back.
    [8, 0, rows('PPPPPPPP', 8)],
    [16, 0, rows('CCCCCCCC', 8)],
    [0, 8, side],
    [
      8,
      8,
      [
        'PPPOOPPP',
        'PPPPOPPP',
        'PPPPPPPP',
        'PEWPPEWP',
        'PEEPPEEP',
        'CCCCCCCC',
        'CCCMMCCC',
        'CCCCCCCC',
      ],
    ],
    [16, 8, flipped],
    [24, 8, rows('OOOOOOOO', 8)],
    // Hat layer: the leaf ears.
    [40, 8, ['GL....LG', 'G......G']],
    [32, 8, hatSide],
    [48, 8, hatSide.map((row) => row.split('').reverse().join(''))],
    // Body: its tops and sides plain, a cream belly in front.
    [16, 16, rows('PPPPPPPPPPPPPPPPPPPPPPPP', 4)],
    [16, 20, rows('PPPP', 12)],
    [20, 20, [...rows('PPPPPPPP', 2), ...rows('PPCCCCPP', 8), ...rows('PPPPPPPP', 2)]],
    [28, 20, rows('PPPPPPPPPPPP', 12)],
    // Arms (right, left) and legs (right, left): tops plain, every side the same.
    [40, 16, rows('PPPPPPPPPPPPPPPP', 4)],
    [32, 48, rows('PPPPPPPPPPPPPPPP', 4)],
    [0, 16, rows('PPPPPPPPPPPPPPPP', 4)],
    [16, 48, rows('PPPPPPPPPPPPPPPP', 4)],
    ...limbs(40, 16, arm),
    ...limbs(32, 48, arm),
    ...limbs(0, 16, leg),
    ...limbs(16, 48, leg),
  ];
})();

/** Our own figure for a player without a skin, and for "how players without the mod see
 * you": the game shows its own skin there, which the launcher may not copy. */
export function plainSkin(): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  canvas.width = 64;
  canvas.height = 64;
  const context = canvas.getContext('2d');
  if (context === null) return canvas;
  for (const [left, top, picture] of FENNEC) {
    picture.forEach((row, y) => {
      for (let x = 0; x < row.length; x++) {
        const color = FENNEC_COLORS[row.charAt(x)];
        if (color === undefined) continue;
        context.fillStyle = `rgb(${String(color[0])} ${String(color[1])} ${String(color[2])})`;
        context.fillRect(left + x, top + y, 1, 1);
      }
    });
  }
  return canvas;
}

/** The OS setting "reduce motion", or animations off in "Themes": frames and the character stay still. */
export function reducedMotion(): boolean {
  return motionReduced();
}

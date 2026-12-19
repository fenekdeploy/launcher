// The frames of an animated skin (stage 5): a strip of whole skins one under
// another, each with its time, as our format keeps them. The editor changes
// the list only through these, so the bounds hold whatever the screen does.
import { type Frame, Picture } from './picture';

/** As the skins service takes them (services/skins/src/texture.rs). */
/** A skin's width a file may open with: 64, 128 or 256, or 512 and 1024 made 256. */
export const openableWidth = (n: number) => [64, 128, 256, 512, 1024].includes(n);

export const FRAMES_MAX = 32;
export const FRAME_MS_MIN = 50;
export const FRAME_MS_MAX = 10_000;
export const FRAME_MS_DEFAULT = 100;

/** A frame's time within the bounds; anything that is not a number is the default. */
export function frameMs(value: number): number {
  if (!Number.isFinite(value)) return FRAME_MS_DEFAULT;
  return Math.min(FRAME_MS_MAX, Math.max(FRAME_MS_MIN, Math.round(value)));
}

/** Frames from pictures of one size and their times (missing or junk ones default). */
export function framesOf(pictures: readonly Picture[], ms: readonly number[] | null): Frame[] {
  const size = pictures[0]?.size ?? 0;
  return pictures
    .slice(0, FRAMES_MAX)
    .filter((p) => p.size === size)
    .map((picture, i) => ({
      picture,
      ms: frameMs(ms?.[i] ?? (ms?.length === 1 ? (ms[0] ?? NaN) : NaN)),
    }));
}

/** The list with frame `at` repeated after it, the copy current; unchanged at 32. */
export function repeated(list: readonly Frame[], at: number): Frame[] | null {
  const frame = list[at];
  if (frame === undefined || list.length >= FRAMES_MAX) return null;
  const copy = { picture: frame.picture.clone(), ms: frame.ms };
  return [...list.slice(0, at + 1), copy, ...list.slice(at + 1)];
}

/** The list without frame `at`; the last frame stays. */
export function removed(list: readonly Frame[], at: number): Frame[] | null {
  if (list.length <= 1 || at < 0 || at >= list.length) return null;
  return list.filter((_, i) => i !== at);
}

/** The list with frame `from` moved to place `to`. */
export function moved(list: readonly Frame[], from: number, to: number): Frame[] | null {
  if (from === to || from < 0 || to < 0 || from >= list.length || to >= list.length) return null;
  const next = [...list];
  const [frame] = next.splice(from, 1);
  if (frame === undefined) return null;
  next.splice(to, 0, frame);
  return next;
}

/** The list with frame `at` shown for `ms` (or every frame, when `at` is null). */
export function timed(list: readonly Frame[], at: number | null, ms: number): Frame[] | null {
  const value = frameMs(ms);
  if (at !== null && list[at] === undefined) return null;
  const next = list.map((f, i) =>
    at === null || i === at ? { picture: f.picture, ms: value } : f,
  );
  return next.every((f, i) => f.ms === list[i]?.ms) ? null : next;
}

/** All frames as one picture's pixels, one under another (the saved strip), and
 * their glow levels in the same order. */
export function stripPixels(list: readonly Frame[]): {
  width: number;
  height: number;
  data: Uint8ClampedArray<ArrayBuffer>;
  glow: Uint8Array;
} {
  const width = list[0]?.picture.size ?? 0;
  const data = new Uint8ClampedArray(width * width * 4 * list.length);
  const glow = new Uint8Array(width * width * list.length);
  list.forEach((f, i) => {
    data.set(f.picture.data, i * width * width * 4);
    glow.set(f.picture.glow, i * width * width);
  });
  return { width, height: width * list.length, data, glow };
}

/** The frames' times for the upload, or null for a still skin. */
export function timesOf(list: readonly Frame[]): number[] | null {
  return list.length > 1 ? list.map((f) => f.ms) : null;
}

/** The pictures of a strip's pixels (`height` a whole number of squares, at most 32),
 * each with its part of the strip's glow, if it has one. */
export function splitStrip(
  width: number,
  height: number,
  data: Uint8ClampedArray,
  glow: Uint8Array | null = null,
): Picture[] {
  if (width <= 0 || height % width !== 0 || data.length !== width * height * 4) return [];
  const levels = glow !== null && glow.length === width * height ? glow : null;
  const count = Math.min(FRAMES_MAX, height / width);
  const one = width * width;
  return Array.from(
    { length: count },
    (_, i) =>
      new Picture(
        width,
        data.slice(i * one * 4, (i + 1) * one * 4),
        levels?.slice(i * one, (i + 1) * one),
      ),
  );
}

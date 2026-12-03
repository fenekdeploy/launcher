// The picture the editor works on: the frames of a texture as plain pixels, and the
// history of their changes. Nothing here touches the page: the screen draws from it.

/** A colour as the editor keeps it: red, green, blue and alpha, 0–255 each. */
export interface Rgba {
  r: number;
  g: number;
  b: number;
  a: number;
}

/** The brightest glow level: as bright as in full light. */
export const GLOW_FULL = 15;

/**
 * A square texture's pixels, four bytes each (RGBA), rows from the top, and how much
 * each glows in the dark, 0 to 15. Words `0…n-1` are the colours and words
 * `n…2n-1` the glow levels, so a step of the history keeps either the same way.
 */
export class Picture {
  readonly size: number;
  readonly data: Uint8ClampedArray;
  readonly glow: Uint8Array;

  constructor(size: number, data?: Uint8ClampedArray, glow?: Uint8Array) {
    if (!Number.isInteger(size) || size <= 0 || size > 1024) {
      throw new RangeError('a picture is 1 to 1024 pixels wide');
    }
    if (data !== undefined && data.length !== size * size * 4) {
      throw new RangeError('the pixels do not match the size');
    }
    if (glow !== undefined && glow.length !== size * size) {
      throw new RangeError('the glow does not match the size');
    }
    this.size = size;
    this.data = data ?? new Uint8ClampedArray(size * size * 4);
    this.glow = glow ?? new Uint8Array(size * size);
    for (let i = 0; i < this.glow.length; i++) {
      if ((this.glow[i] ?? 0) > GLOW_FULL) this.glow[i] = GLOW_FULL;
    }
  }

  clone(): Picture {
    return new Picture(this.size, this.data.slice(), this.glow.slice());
  }

  /** How many pixels it has: the first glow word. */
  get pixels(): number {
    return this.size * this.size;
  }

  /** One colour packed into a number (r in the lowest byte), for quick compares; from
   * `pixels` on, a pixel's glow level. */
  word(index: number): number {
    const n = this.pixels;
    if (index >= n) return this.glow[index - n] ?? 0;
    const i = index * 4;
    const d = this.data;
    return (
      ((d[i] ?? 0) | ((d[i + 1] ?? 0) << 8) | ((d[i + 2] ?? 0) << 16) | ((d[i + 3] ?? 0) << 24)) >>>
      0
    );
  }

  setWord(index: number, word: number) {
    const n = this.pixels;
    if (index >= n) {
      if (index < 2 * n) this.glow[index - n] = Math.min(Math.max(word, 0), GLOW_FULL);
      return;
    }
    const i = index * 4;
    this.data[i] = word & 255;
    this.data[i + 1] = (word >>> 8) & 255;
    this.data[i + 2] = (word >>> 16) & 255;
    this.data[i + 3] = (word >>> 24) & 255;
  }

  get(index: number): Rgba {
    return unpack(this.word(index));
  }

  alpha(index: number): number {
    return this.data[index * 4 + 3] ?? 0;
  }

  /** A pixel's glow level, 0 to 15. */
  level(index: number): number {
    return this.glow[index] ?? 0;
  }

  /** Whether anything seen glows. */
  glows(): boolean {
    for (let i = 0; i < this.glow.length; i++) {
      if ((this.glow[i] ?? 0) > 0 && this.alpha(i) > 0) return true;
    }
    return false;
  }
}

export function pack(c: Rgba): number {
  return ((c.r & 255) | ((c.g & 255) << 8) | ((c.b & 255) << 16) | ((c.a & 255) << 24)) >>> 0;
}

export function unpack(word: number): Rgba {
  return { r: word & 255, g: (word >>> 8) & 255, b: (word >>> 16) & 255, a: (word >>> 24) & 255 };
}

const HEX = /^#?([0-9a-f]{6})([0-9a-f]{2})?$/i;

/** `#rrggbb` or `#rrggbbaa` as typed; anything else is null. */
export function parseHex(text: string): Rgba | null {
  const m = HEX.exec(text.trim());
  if (m === null) return null;
  const rgb = m[1] ?? '';
  return {
    r: parseInt(rgb.slice(0, 2), 16),
    g: parseInt(rgb.slice(2, 4), 16),
    b: parseInt(rgb.slice(4, 6), 16),
    a: m[2] === undefined ? 255 : parseInt(m[2], 16),
  };
}

export function hexOf(c: Rgba): string {
  const two = (n: number) => n.toString(16).padStart(2, '0');
  return `#${two(c.r)}${two(c.g)}${two(c.b)}${c.a === 255 ? '' : two(c.a)}`;
}

/** How far apart two colours are: the largest difference of one channel. */
export function distance(a: number, b: number): number {
  let most = 0;
  for (let shift = 0; shift < 32; shift += 8) {
    const d = Math.abs(((a >>> shift) & 255) - ((b >>> shift) & 255));
    if (d > most) most = d;
  }
  return most;
}

/** One step of the history: the pixels it changed, as they were and became. */
export interface Change {
  index: Uint32Array;
  before: Uint32Array;
  after: Uint32Array;
  /** The frame it was made on. */
  picture?: Picture;
  /** The same step on other frames ("On all frames"). */
  others?: Change[];
}

/** Collects one step's pixels (a pencil stroke, a fill) as it is made, keeping the
 * colour each pixel had before the step's first touch of it. A step made on all
 * frames sets the same pixels on the `others` too. */
export class Step {
  private readonly picture: Picture;
  private readonly before = new Map<number, number>();
  private readonly others: Step[];

  constructor(picture: Picture, others: readonly Picture[] = []) {
    this.picture = picture;
    this.others = others.filter((o) => o !== picture).map((o) => new Step(o));
  }

  set(index: number, word: number) {
    for (const other of this.others) other.set(index, word);
    const was = this.picture.word(index);
    if (!this.before.has(index)) {
      if (was === word) return;
      this.before.set(index, was);
    }
    this.picture.setWord(index, word);
  }

  /** The change made, or null when every pixel ended as it began. */
  done(): Change | null {
    return joined([this.own(), ...this.others.map((o) => o.own())]);
  }

  private own(): Change | null {
    const index: number[] = [];
    const before: number[] = [];
    const after: number[] = [];
    for (const [i, was] of this.before) {
      const now = this.picture.word(i);
      if (now === was) continue;
      index.push(i);
      before.push(was);
      after.push(now);
    }
    if (index.length === 0) return null;
    return {
      index: Uint32Array.from(index),
      before: Uint32Array.from(before),
      after: Uint32Array.from(after),
      picture: this.picture,
    };
  }
}

/** Changes made on several frames as one step of the history; null when none changed. */
export function joined(changes: readonly (Change | null)[]): Change | null {
  const made = changes.filter((c): c is Change => c !== null);
  const [first, ...rest] = made;
  if (first === undefined) return null;
  return rest.length === 0 ? first : { ...first, others: [...(first.others ?? []), ...rest] };
}

/** One frame of an animation: its picture and how long it shows. */
export interface Frame {
  readonly picture: Picture;
  readonly ms: number;
}

/** The frames being edited and which of them is on the screen. */
export class Frames {
  list: readonly Frame[];
  current: number;

  constructor(list: readonly Frame[], current = 0) {
    if (list.length === 0) throw new RangeError('at least one frame');
    this.list = list;
    this.current = Math.min(Math.max(0, current), list.length - 1);
  }

  get picture(): Picture {
    const frame = this.list[this.current] ?? this.list[0];
    if (frame === undefined) throw new RangeError('no frame');
    return frame.picture;
  }
}

/** A change of the frames themselves (one repeated, removed, moved or timed). */
interface Reframe {
  before: { list: readonly Frame[]; current: number };
  after: { list: readonly Frame[]; current: number };
}

type Entry = { pixels: Change } | { frames: Reframe };

export const HISTORY_STEPS = 200;

function put(change: Change, fallback: Picture | undefined, which: 'before' | 'after') {
  const picture = change.picture ?? fallback;
  if (picture !== undefined) {
    const words = change[which];
    change.index.forEach((i, n) => {
      picture.setWord(i, words[n] ?? 0);
    });
  }
  for (const other of change.others ?? []) put(other, undefined, which);
}

/** Undo and redo, up to 200 steps back: pixels on any frame, and the frames. */
export class History {
  private readonly done: Entry[] = [];
  private readonly undone: Entry[] = [];
  private readonly limit: number;
  private readonly frames: Frames | null;

  constructor(limit = HISTORY_STEPS, frames: Frames | null = null) {
    this.limit = limit;
    this.frames = frames;
  }

  push(change: Change | null) {
    if (change === null) return;
    this.add({ pixels: change });
  }

  /** Puts these frames in, as one step that can be undone. */
  reframe(list: readonly Frame[], current: number) {
    const f = this.frames;
    if (f === null || list.length === 0) return;
    const before = { list: f.list, current: f.current };
    f.list = list;
    f.current = Math.min(Math.max(0, current), list.length - 1);
    this.add({ frames: { before, after: { list: f.list, current: f.current } } });
  }

  private add(entry: Entry) {
    this.done.push(entry);
    if (this.done.length > this.limit) this.done.shift();
    this.undone.length = 0;
  }

  undo(picture?: Picture): boolean {
    const entry = this.done.pop();
    if (entry === undefined) return false;
    this.apply(entry, 'before', picture);
    this.undone.push(entry);
    return true;
  }

  redo(picture?: Picture): boolean {
    const entry = this.undone.pop();
    if (entry === undefined) return false;
    this.apply(entry, 'after', picture);
    this.done.push(entry);
    return true;
  }

  private apply(entry: Entry, which: 'before' | 'after', picture: Picture | undefined) {
    const f = this.frames;
    if ('frames' in entry) {
      if (f === null) return;
      f.list = entry.frames[which].list;
      f.current = entry.frames[which].current;
      return;
    }
    put(entry.pixels, picture, which);
    // The frame the step was made on comes to the screen.
    const at = f?.list.findIndex((frame) => frame.picture === entry.pixels.picture) ?? -1;
    if (f !== null && at >= 0) f.current = at;
  }

  get canUndo(): boolean {
    return this.done.length > 0;
  }

  get canRedo(): boolean {
    return this.undone.length > 0;
  }

  clear() {
    this.done.length = 0;
    this.undone.length = 0;
  }
}

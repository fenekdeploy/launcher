// Pictures in and out of the editor (PNG files and canvases) and its drafts, kept on
// this device only: in the launcher's webview storage, on the site in the browser's.
import { fromLegacy, resized } from './convert';
import {
  FRAMES_MAX,
  FRAME_MS_MAX,
  FRAME_MS_MIN,
  openableWidth,
  splitStrip,
  stripPixels,
} from './frames';
import { bytesOfDataUrl, dataUrlOf, glowOf, withGlow } from './glow';
import { type EditorSize, isEditorSize } from './layout';
import { type Frame, Picture } from './picture';
import { dataUrlBytes, isPngDataUrl, looksSlim } from '../textures';
import { basedOnOf } from '../basedOn';
import type { BasedOn } from '../../../lib/contracts';

/** Largest skin file the service takes. */
export const SKIN_MAX_BYTES = 2 * 1024 * 1024;
/** Most pixels of a whole strip, as the service takes it. */
const PIXELS_MAX = 16_777_216;

export function toCanvas(picture: Picture): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  canvas.width = picture.size;
  canvas.height = picture.size;
  canvas
    .getContext('2d')
    ?.putImageData(new ImageData(picture.data.slice(), picture.size, picture.size), 0, 0);
  return canvas;
}

/** The frames as one PNG, one under another (a still skin is its one picture), with
 * what glows in them in its own chunk. */
export function framesPng(list: readonly Frame[]): string {
  return framesFile(list).png;
}

/** {@link framesPng}, and whether the glow was left out because it is too much for a file. */
export function framesFile(list: readonly Frame[]): { png: string; glowLost: boolean } {
  const { width, height, data, glow } = stripPixels(list);
  // A see-through pixel shows no glow in the editor or the game: none is kept for it.
  for (let i = 0; i < glow.length; i++) if (data[i * 4 + 3] === 0) glow[i] = 0;
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  canvas.getContext('2d')?.putImageData(new ImageData(data, width, height), 0, 0);
  const plain = canvas.toDataURL('image/png');
  if (!glow.some((level) => level > 0)) return { png: plain, glowLost: false };
  const bytes = bytesOfDataUrl(plain);
  const lit = bytes === null ? null : withGlow(bytes, glow);
  return lit === null ? { png: plain, glowLost: true } : { png: dataUrlOf(lit), glowLost: false };
}

/** What an opened picture became, and what the screen should say about it. */
export interface Opened {
  picture: Picture;
  slim: boolean;
  /** The old 64×32 layout, made 64×64. */
  legacy: boolean;
  /** Larger than the editor's sizes, made 256. */
  shrunk: boolean;
  /** Every frame (the first is `picture`). */
  frames: Picture[];
}

/** A skin from an image: 64, 128 or 256 square, the old half-height layout, a strip
 * of frames or a larger HD skin (made 256). Anything else is null. `glow` is the
 * file's glow, a level for each pixel of the whole image (the old layout has none). */
export function openImage(
  image: CanvasImageSource & { width: number; height: number },
  glow: Uint8Array | null = null,
): Opened | null {
  const { width, height } = image;
  if (!openableWidth(width)) return null;
  const legacy = height * 2 === width;
  if (!legacy && (height < width || height % width !== 0 || height / width > FRAMES_MAX)) {
    return null;
  }
  if (width * height > PIXELS_MAX) return null;
  const count = legacy ? 1 : height / width;
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = legacy ? height : width * count;
  const context = canvas.getContext('2d', { willReadFrequently: true });
  if (context === null) return null;
  context.imageSmoothingEnabled = false;
  context.drawImage(image, 0, 0, width, canvas.height, 0, 0, width, canvas.height);
  const data = new Uint8ClampedArray(context.getImageData(0, 0, width, canvas.height).data);
  let frames = legacy
    ? [fromLegacy(width, data)]
    : splitStrip(width, canvas.height, data, glow?.length === width * height ? glow : null);
  const first = frames[0];
  if (first === undefined) return null;
  const slim = !legacy && looksSlim(count === 1 ? canvas : toCanvas(first));
  const shrunk = first.size > 256;
  if (shrunk) frames = frames.map((f) => resized(f, 256));
  const picture = frames[0] ?? first;
  return { picture, slim, legacy, shrunk, frames };
}

/** A skin from a PNG `data:` URL, with its glow (`openImage`). */
export async function openPng(src: string): Promise<Opened | null> {
  const image = await loadPicture(src);
  const bytes = bytesOfDataUrl(src);
  const glow = bytes === null ? null : glowOf(bytes, image.width * image.height);
  return openImage(image, glow);
}

function loadPicture(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => {
      resolve(image);
    };
    image.onerror = () => {
      reject(new Error('not an image'));
    };
    image.src = src;
  });
}

/** A file as a `data:` URL (the CSPs allow images from data:, not from blob:). */
export function readDataUrl(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === 'string') resolve(reader.result);
      else reject(new Error('not read'));
    };
    reader.onerror = () => {
      reject(new Error('not read'));
    };
    reader.readAsDataURL(file);
  });
}

// ---------------------------------------------------------------- drafts

export const DRAFTS_KEY = 'skins.editor.drafts';
export const DRAFTS_MAX = 10;
const NAME_MAX = 64;
const ID = /^[a-z0-9]{8,24}$/;

export interface EditorDraft {
  id: string;
  name: string;
  slim: boolean;
  size: EditorSize;
  /** The picture, a PNG `data:` URL: the frames one under another. */
  png: string;
  /** Each frame's time, for an animation. */
  frameMs?: number[];
  /** When it was saved, milliseconds. */
  at: number;
  /** The catalog entry a remix started from: it goes with the picture. */
  basedOn?: BasedOn;
}

function isDraft(value: unknown): value is EditorDraft {
  if (typeof value !== 'object' || value === null) return false;
  const d = value as Record<string, unknown>;
  return (
    typeof d.id === 'string' &&
    ID.test(d.id) &&
    typeof d.name === 'string' &&
    d.name.length <= NAME_MAX &&
    typeof d.slim === 'boolean' &&
    typeof d.size === 'number' &&
    isEditorSize(d.size) &&
    isPngDataUrl(d.png) &&
    dataUrlBytes(d.png) <= SKIN_MAX_BYTES &&
    typeof d.at === 'number' &&
    Number.isFinite(d.at) &&
    (d.basedOn === undefined || (d.basedOn !== null && basedOnOf(d.basedOn) !== undefined)) &&
    (d.frameMs === undefined ||
      (Array.isArray(d.frameMs) &&
        d.frameMs.length >= 2 &&
        d.frameMs.length <= FRAMES_MAX &&
        d.frameMs.every(
          (ms) =>
            typeof ms === 'number' &&
            Number.isInteger(ms) &&
            ms >= FRAME_MS_MIN &&
            ms <= FRAME_MS_MAX,
        )))
  );
}

/** Where drafts are kept: the page's storage, or none (a private window). */
export interface DraftStore {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

function storage(): DraftStore | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

/** The drafts on this device, newest first; anything unreadable is left out. */
export function readDrafts(store: DraftStore | null = storage()): EditorDraft[] {
  if (store === null) return [];
  try {
    const raw: unknown = JSON.parse(store.getItem(DRAFTS_KEY) ?? '[]');
    if (!Array.isArray(raw)) return [];
    return raw
      .filter(isDraft)
      .sort((a, b) => b.at - a.at)
      .slice(0, DRAFTS_MAX);
  } catch {
    return [];
  }
}

/** Keeps a draft (replacing one of the same id), the oldest dropped past ten and
 * while the storage has no room for them; whether it was kept (storage may be off). */
export function saveDraft(draft: EditorDraft, store: DraftStore | null = storage()): boolean {
  if (store === null || !isDraft(draft)) return false;
  const others = readDrafts(store).filter((d) => d.id !== draft.id);
  const next = [draft, ...others].slice(0, DRAFTS_MAX);
  for (; next.length > 0; next.pop()) {
    try {
      store.setItem(DRAFTS_KEY, JSON.stringify(next));
      return true;
    } catch {
      // No room: again without the oldest.
    }
  }
  return false;
}

export function removeDraft(id: string, store: DraftStore | null = storage()): void {
  if (store === null) return;
  try {
    store.setItem(DRAFTS_KEY, JSON.stringify(readDrafts(store).filter((d) => d.id !== id)));
  } catch {
    // Nothing kept, nothing to remove.
  }
}

export function newDraftId(): string {
  const bytes = new Uint8Array(8);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(36).padStart(2, '0'))
    .join('')
    .slice(0, 16);
}

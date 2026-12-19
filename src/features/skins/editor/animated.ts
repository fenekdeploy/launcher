// GIF and animated PNG files opened in the editor (stage 5, "GIF and APNG import").
// The launcher has the core's import (skins_import.rs) for them; the site decodes them in
// the browser with WebCodecs' ImageDecoder where there is one. Both end as what the
// editor opens: one PNG strip of square frames and a time for each frame.
import { FRAMES_MAX, frameMs, openableWidth } from './frames';

/** What an import made of a file: a strip PNG `data:` URL and each frame's time. */
export interface ImportedAnimation {
  png: string;
  frameMs: number[];
  /** Frames in the file, before any were left out. */
  from: number;
}

/** The editor's way to read an animated file; null where it cannot. */
export type AnimationImport = (file: File) => Promise<ImportedAnimation | null>;

/** Most frames read from a file, before thinning to 32 (as the core). */
export const SOURCE_FRAMES_MAX = 256;
/** Largest file read, as the core's import. */
export const IMPORT_MAX_BYTES = 8 * 1024 * 1024;
/** A GIF delay this short or shorter shows as 100 ms, as browsers do. */
const SHORTEST_DELAY_MS = 10;

const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

function ascii(bytes: Uint8Array, at: number, length: number): string {
  return String.fromCharCode(...bytes.subarray(at, at + length));
}

/** Whether a file's first bytes are a GIF, an animated PNG (an `acTL` chunk before
 * the first `IDAT`) or neither; read from the content, never from the name. */
export function animatedKind(bytes: Uint8Array): 'gif' | 'apng' | null {
  const head = ascii(bytes, 0, 6);
  if (head === 'GIF87a' || head === 'GIF89a') return 'gif';
  if (bytes.length < 16 || PNG_SIGNATURE.some((b, i) => bytes[i] !== b)) return null;
  let at = 8;
  while (at + 8 <= bytes.length) {
    const length =
      ((bytes[at] ?? 0) * 0x1000000 +
        ((bytes[at + 1] ?? 0) << 16) +
        ((bytes[at + 2] ?? 0) << 8) +
        (bytes[at + 3] ?? 0)) >>>
      0;
    const type = ascii(bytes, at + 4, 4);
    if (type === 'acTL') return 'apng';
    if (type === 'IDAT' || type === 'IEND') return null;
    at += 12 + length;
  }
  return null;
}

/** Which frames of `count` are kept, at most 32, and how long each lasts: every
 * `step`-th frame, lasting as long as the frames left out after it. */
export function thinned(durations: readonly number[]): { keep: number[]; ms: number[] } {
  const count = Math.min(durations.length, SOURCE_FRAMES_MAX);
  const step = Math.max(1, Math.ceil(count / FRAMES_MAX));
  const keep: number[] = [];
  const ms: number[] = [];
  for (let i = 0; i < count; i += step) {
    keep.push(i);
    let sum = 0;
    for (let j = i; j < Math.min(count, i + step); j++) {
      const one = durations[j] ?? 0;
      sum += one <= SHORTEST_DELAY_MS ? 100 : one;
    }
    ms.push(frameMs(sum));
  }
  return { keep, ms };
}

// WebCodecs' ImageDecoder, as much of it as is used here.
interface DecodedFrame {
  image: CanvasImageSource & {
    displayWidth: number;
    displayHeight: number;
    duration: number | null;
    close(): void;
  };
}
interface Decoder {
  tracks: { ready: Promise<void>; selectedTrack: { frameCount: number } | null };
  completed: Promise<void>;
  decode(options: { frameIndex: number }): Promise<DecodedFrame>;
  close(): void;
}
interface DecoderClass {
  new (init: { data: ReadableStream<Uint8Array> | ArrayBuffer; type: string }): Decoder;
  isTypeSupported(type: string): Promise<boolean>;
}

/** Whether a frame of this size can be taken: its width and height in pixels. */
export type FrameFits = (width: number, height: number) => boolean;

/** The editor's frames: square skins of 64 to 1024 pixels. */
const EDITOR_FRAME: FrameFits = (width, height) => height === width && openableWidth(width);

/** Reads a GIF or animated PNG in the browser (WebCodecs) into a strip of frames, each
 * frame as `fits` takes it; null where the browser cannot, or the frames do not fit. */
export async function decodeStrip(file: File, fits: FrameFits): Promise<ImportedAnimation | null> {
  const Found = (globalThis as { ImageDecoder?: DecoderClass }).ImageDecoder;
  if (Found === undefined || file.size > IMPORT_MAX_BYTES) return null;
  const head = new Uint8Array(await file.slice(0, 64 * 1024).arrayBuffer());
  const kind = animatedKind(head);
  if (kind === null) return null;
  const type = kind === 'gif' ? 'image/gif' : 'image/png';
  if (!(await Found.isTypeSupported(type).catch(() => false))) return null;
  const decoder = new Found({ data: await file.arrayBuffer(), type });
  try {
    await decoder.tracks.ready;
    await decoder.completed;
    const count = Math.min(decoder.tracks.selectedTrack?.frameCount ?? 0, SOURCE_FRAMES_MAX);
    if (count < 1) return null;
    // Every frame's time first (each frame decoded once, then let go).
    const durations: number[] = [];
    let width = 0;
    let height = 0;
    for (let i = 0; i < count; i++) {
      const { image } = await decoder.decode({ frameIndex: i });
      if (i === 0) {
        width = image.displayWidth;
        height = image.displayHeight;
        if (!fits(width, height)) {
          image.close();
          return null;
        }
      }
      durations.push(Math.round((image.duration ?? 100_000) / 1000));
      image.close();
    }
    const { keep, ms } = thinned(durations);
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height * keep.length;
    const context = canvas.getContext('2d');
    if (context === null) return null;
    for (const [n, index] of keep.entries()) {
      const { image } = await decoder.decode({ frameIndex: index });
      context.drawImage(image, 0, n * height, width, height);
      image.close();
    }
    return { png: canvas.toDataURL('image/png'), frameMs: ms, from: count };
  } catch {
    return null;
  } finally {
    decoder.close();
  }
}

/** Reads a GIF or animated PNG for the editor; null where the browser cannot, or the
 * file is not a square skin of 64 to 1024 pixels in frames. */
export function decodeInBrowser(file: File): Promise<ImportedAnimation | null> {
  return decodeStrip(file, EDITOR_FRAME);
}

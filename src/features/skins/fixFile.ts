// A picked file made into a PNG the service takes (fixTexture.ts), in the launcher
// and on the site: JPEG, WebP and BMP become PNG, a wrong size or layout is fixed
// where it can be, and what changed is said. The format and size are read from the
// content before anything is decoded, so a small file that claims a huge picture
// is refused first. GIF and animated PNG go on as they are (the launcher's core
// reads their frames). A file that needs nothing goes on byte for byte.
import type { SkinKind } from '../../lib/contracts';
import { animatedKind } from './editor/animated';
import { glowOf, withGlow } from './editor/glow';
import {
  FIX_MAX_PIXELS,
  type FixNote,
  type FixRefusal,
  type Pixels,
  fixTexture,
} from './fixTexture';

/** Largest file read, whatever its format (the core's IMPORT_MAX_BYTES). */
export const PICKED_MAX_BYTES = 8 * 1024 * 1024;
/** Largest PNG kept, per kind, as the service takes it. */
export const KEPT_MAX_BYTES = { skin: 2 * 1024 * 1024, cape: 1024 * 1024 } as const;

export type PickedFormat = 'png' | 'apng' | 'gif' | 'jpeg' | 'webp' | 'bmp';

/** The file's names that are read as pictures (the content decides what it is). */
export const PICKED_NAME = /\.(png|apng|gif|jpe?g|webp|bmp)$/i;

export type FixedFile =
  | { ok: true; name: string; bytes: Uint8Array; notes: FixNote[]; format: PickedFormat }
  | { ok: false; refusal: FixRefusal | 'bad_png' };

function ascii(bytes: Uint8Array, at: number, length: number): string {
  return String.fromCharCode(...bytes.subarray(at, at + length));
}

const u16be = (b: Uint8Array, at: number) => ((b[at] ?? 0) << 8) | (b[at + 1] ?? 0);
const u16le = (b: Uint8Array, at: number) => (b[at] ?? 0) | ((b[at + 1] ?? 0) << 8);
const u24le = (b: Uint8Array, at: number) => u16le(b, at) | ((b[at + 2] ?? 0) << 16);
const u32be = (b: Uint8Array, at: number) => (u16be(b, at) * 0x10000 + u16be(b, at + 2)) >>> 0;
const i32le = (b: Uint8Array, at: number) => u16le(b, at) | (u16le(b, at + 2) << 16) | 0;

/** What the file is, by its first bytes; null when none of ours. */
export function pickedFormat(bytes: Uint8Array): PickedFormat | null {
  const animated = animatedKind(bytes);
  if (animated !== null) return animated;
  if (bytes.length >= 8 && bytes[0] === 0x89 && ascii(bytes, 1, 3) === 'PNG') return 'png';
  if (bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) return 'jpeg';
  if (ascii(bytes, 0, 4) === 'RIFF' && ascii(bytes, 8, 4) === 'WEBP') return 'webp';
  if (ascii(bytes, 0, 2) === 'BM') return 'bmp';
  return null;
}

/** The picture's size from its header, or null when the header does not say it. */
export function pictureSize(
  format: PickedFormat,
  bytes: Uint8Array,
): { width: number; height: number } | null {
  switch (format) {
    case 'png':
    case 'apng':
      if (bytes.length < 24 || ascii(bytes, 12, 4) !== 'IHDR') return null;
      return { width: u32be(bytes, 16), height: u32be(bytes, 20) };
    case 'gif':
      if (bytes.length < 10) return null;
      return { width: u16le(bytes, 6), height: u16le(bytes, 8) };
    case 'bmp': {
      if (bytes.length < 26) return null;
      return { width: Math.abs(i32le(bytes, 18)), height: Math.abs(i32le(bytes, 22)) };
    }
    case 'webp': {
      const chunk = ascii(bytes, 12, 4);
      if (chunk === 'VP8X' && bytes.length >= 30) {
        return { width: u24le(bytes, 24) + 1, height: u24le(bytes, 27) + 1 };
      }
      if (chunk === 'VP8 ' && bytes.length >= 30) {
        return { width: u16le(bytes, 26) & 0x3fff, height: u16le(bytes, 28) & 0x3fff };
      }
      if (chunk === 'VP8L' && bytes.length >= 25 && bytes[20] === 0x2f) {
        const [b0, b1, b2, b3] = [bytes[21] ?? 0, bytes[22] ?? 0, bytes[23] ?? 0, bytes[24] ?? 0];
        return {
          width: 1 + (((b1 & 0x3f) << 8) | b0),
          height: 1 + (((b3 & 0x0f) << 10) | (b2 << 2) | ((b1 & 0xc0) >> 6)),
        };
      }
      return null;
    }
    case 'jpeg': {
      let at = 2;
      // Markers until a frame header; each segment says its length.
      for (let steps = 0; at + 9 < bytes.length && steps < 4096; steps++) {
        if (bytes[at] !== 0xff) return null;
        const marker = bytes[at + 1] ?? 0;
        if (marker === 0xff) {
          at += 1;
          continue;
        }
        if (marker === 0xd8 || marker === 0x01 || (marker >= 0xd0 && marker <= 0xd7)) {
          at += 2;
          continue;
        }
        const sof = marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker);
        if (sof) return { width: u16be(bytes, at + 7), height: u16be(bytes, at + 5) };
        if (marker === 0xd9 || marker === 0xda) return null;
        at += 2 + u16be(bytes, at + 2);
      }
      return null;
    }
  }
}

/** The PNG's name for a picked file's name. */
export function pngName(name: string): string {
  const stem = name.replace(/\.[^.]{1,5}$/, '');
  return `${stem || 'skin'}.png`;
}

/** A file going on as it is keeps its name when the name says what it is. */
function keptName(name: string, format: PickedFormat): string {
  if (format === 'gif') return /\.gif$/i.test(name) ? name : `${pngName(name).slice(0, -4)}.gif`;
  return /\.(png|apng)$/i.test(name) ? name : pngName(name);
}

async function decode(bytes: Uint8Array): Promise<Pixels | null> {
  try {
    const bitmap = await createImageBitmap(new Blob([bytes as BlobPart]), {
      premultiplyAlpha: 'none',
      colorSpaceConversion: 'none',
    });
    const canvas = document.createElement('canvas');
    canvas.width = bitmap.width;
    canvas.height = bitmap.height;
    const context = canvas.getContext('2d', { willReadFrequently: true });
    if (context === null) {
      bitmap.close();
      return null;
    }
    context.drawImage(bitmap, 0, 0);
    bitmap.close();
    const image = context.getImageData(0, 0, canvas.width, canvas.height);
    return { width: image.width, height: image.height, data: image.data };
  } catch {
    return null;
  }
}

async function encode(p: Pixels): Promise<Uint8Array | null> {
  const canvas = document.createElement('canvas');
  canvas.width = p.width;
  canvas.height = p.height;
  const context = canvas.getContext('2d');
  if (context === null) return null;
  context.putImageData(new ImageData(new Uint8ClampedArray(p.data), p.width, p.height), 0, 0);
  const blob = await new Promise<Blob | null>((resolve) => {
    canvas.toBlob(resolve, 'image/png');
  });
  return blob === null ? null : new Uint8Array(await blob.arrayBuffer());
}

/** A picked file for `kind`, made into one the service takes, or why it cannot be. */
export async function fixPicked(
  kind: SkinKind,
  name: string,
  bytes: Uint8Array,
  slim: boolean | null = null,
): Promise<FixedFile> {
  if (bytes.length > PICKED_MAX_BYTES) return { ok: false, refusal: 'too_large' };
  const format = pickedFormat(bytes);
  if (format === null) return { ok: false, refusal: 'bad_png' };
  if (format === 'gif' || format === 'apng') {
    return { ok: true, name: keptName(name, format), bytes, notes: [], format };
  }
  const header = pictureSize(format, bytes);
  if (header === null || header.width < 1 || header.height < 1) {
    return { ok: false, refusal: 'bad_png' };
  }
  if (header.width * header.height > FIX_MAX_PIXELS) return { ok: false, refusal: 'too_large' };
  const pixels = await decode(bytes);
  // Where the page cannot decode, a PNG goes on as it is: the core checks it.
  if (pixels === null) {
    return format === 'png'
      ? { ok: true, name: keptName(name, format), bytes, notes: [], format }
      : { ok: false, refusal: 'bad_png' };
  }
  const fixed = fixTexture(kind, pixels, slim);
  if (!fixed.ok) return fixed;
  const max = KEPT_MAX_BYTES[kind];
  if (format === 'png' && !fixed.changed && bytes.length <= max) {
    return { ok: true, name: keptName(name, format), bytes, notes: [], format };
  }
  const notes: FixNote[] = [...fixed.notes];
  if (format !== 'png') notes.unshift({ kind: 'converted', format });
  else if (!fixed.changed) notes.push({ kind: 'compressed' });
  let png = await encode(fixed.pixels);
  if (png === null) return { ok: false, refusal: 'bad_png' };
  // The canvas drops what glows: it goes back in where every pixel kept its place.
  const glow = format === 'png' ? glowOf(bytes, header.width * header.height) : null;
  if (glow?.some((level) => level > 0) === true) {
    const same = fixed.pixels.width === header.width && fixed.pixels.height === header.height;
    const lit = same ? withGlow(png, glow) : null;
    if (lit === null) notes.push({ kind: 'glowLost' });
    else png = lit;
  }
  if (png.length > max) return { ok: false, refusal: 'too_large' };
  return { ok: true, name: pngName(name), bytes: png, notes, format };
}

/** Base64 of bytes, in pieces small enough for `String.fromCharCode`. */
export function base64Of(bytes: Uint8Array): string {
  let text = '';
  for (let at = 0; at < bytes.length; at += 0x8000) {
    text += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  }
  return btoa(text);
}

/** Bytes of base64 text, or null when it is not base64. */
export function bytesOf(base64: string): Uint8Array | null {
  try {
    const text = atob(base64);
    const out = new Uint8Array(text.length);
    for (let i = 0; i < text.length; i++) out[i] = text.charCodeAt(i);
    return out;
  } catch {
    return null;
  }
}

// What glows in the dark in a PNG the editor opens or makes: the private chunk
// `fkGl`, one level (0–15) per pixel of the whole strip, as shared/skin-recipe's glow.rs
// writes and reads it. A version byte (1), then runs: a level and how many pixels in a
// row have it (LEB128). Everything is checked before use, as the service and the mod do:
// each chunk's CRC, one glow chunk only, levels up to 15, runs that cover the picture.
import { GLOW_FULL } from './picture';

const CHUNK = [0x66, 0x6b, 0x47, 0x6c]; // "fkGl"
const VERSION = 1;
/** A chunk larger than this is refused unread. */
const MAX_BYTES = 512 * 1024;
const SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const IEND = [0x49, 0x45, 0x4e, 0x44];

let table: Uint32Array | null = null;

/** CRC-32 as PNG uses it (reflected, 0xEDB88320). */
export function crc32(bytes: Uint8Array): number {
  if (table === null) {
    table = new Uint32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      table[n] = c >>> 0;
    }
  }
  let c = 0xffffffff;
  for (const b of bytes) c = (table[(c ^ b) & 255] ?? 0) ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function u32(bytes: Uint8Array, at: number): number {
  return (
    (((bytes[at] ?? 0) << 24) |
      ((bytes[at + 1] ?? 0) << 16) |
      ((bytes[at + 2] ?? 0) << 8) |
      (bytes[at + 3] ?? 0)) >>>
    0
  );
}

function same(bytes: Uint8Array, at: number, want: readonly number[]): boolean {
  return want.every((b, i) => bytes[at + i] === b);
}

interface Chunk {
  type: Uint8Array;
  data: Uint8Array;
  start: number;
  end: number;
}

/** The chunks after the signature, each checked against its CRC; null when the file is
 * not a whole PNG up to IEND. */
function chunks(png: Uint8Array): Chunk[] | null {
  if (png.length < 8 || !same(png, 0, SIGNATURE)) return null;
  const out: Chunk[] = [];
  let at = 8;
  while (at + 12 <= png.length) {
    const length = u32(png, at);
    const end = at + 12 + length;
    if (length > 0x7fffffff || end > png.length) return null;
    const typed = png.subarray(at + 4, at + 8 + length);
    if (crc32(typed) !== u32(png, at + 8 + length)) return null;
    out.push({
      type: png.subarray(at + 4, at + 8),
      data: png.subarray(at + 8, at + 8 + length),
      start: at,
      end,
    });
    if (same(png, at + 4, IEND)) return out;
    at = end;
  }
  return null;
}

/** The runs of a mask (levels above 15 count as 15). */
export function encodeGlow(levels: Uint8Array): Uint8Array {
  const out: number[] = [VERSION];
  let i = 0;
  while (i < levels.length) {
    const level = Math.min(levels[i] ?? 0, GLOW_FULL);
    let run = 1;
    while (i + run < levels.length && Math.min(levels[i + run] ?? 0, GLOW_FULL) === level) run++;
    out.push(level);
    let n = run;
    for (;;) {
      const byte = n & 0x7f;
      n = Math.floor(n / 128);
      if (n === 0) {
        out.push(byte);
        break;
      }
      out.push(byte | 0x80);
    }
    i += run;
  }
  return Uint8Array.from(out);
}

/** The mask in a chunk's data for `pixels` pixels, or null when it is not one. */
export function decodeGlow(data: Uint8Array, pixels: number): Uint8Array | null {
  if (data.length < 1 || data.length > MAX_BYTES || data[0] !== VERSION) return null;
  if (!Number.isInteger(pixels) || pixels <= 0) return null;
  const out = new Uint8Array(pixels);
  let filled = 0;
  let at = 1;
  while (at < data.length) {
    const level = data[at++] ?? 0;
    if (level > GLOW_FULL) return null;
    let run = 0;
    let shift = 0;
    for (;;) {
      if (at >= data.length) return null;
      const byte = data[at++] ?? 0;
      run += (byte & 0x7f) * 2 ** shift;
      if ((byte & 0x80) === 0) break;
      shift += 7;
      if (shift > 28) return null;
    }
    if (run === 0 || run > pixels - filled) return null;
    out.fill(level, filled, filled + run);
    filled += run;
  }
  return filled === pixels ? out : null;
}

/** The mask of a PNG `pixels` pixels large; null without one, or when the file or its
 * chunk is broken (the picture then opens without a glow). */
export function glowOf(png: Uint8Array, pixels: number): Uint8Array | null {
  const list = chunks(png);
  if (list === null) return null;
  const found = list.filter((c) => same(c.type, 0, CHUNK));
  const [only] = found;
  if (found.length !== 1 || only === undefined) return null;
  return decodeGlow(only.data, pixels);
}

/** The same PNG with this mask as its one glow chunk, just before IEND; with no mask,
 * or one where nothing glows, without one. Null when `png` is not a whole PNG. */
export function withGlow(png: Uint8Array, levels: Uint8Array | null): Uint8Array | null {
  const list = chunks(png);
  const last = list?.[list.length - 1];
  if (list === null || last === undefined) return null;
  const parts: Uint8Array[] = [png.subarray(0, 8)];
  for (const c of list) {
    if (c === last) break;
    if (!same(c.type, 0, CHUNK)) parts.push(png.subarray(c.start, c.end));
  }
  if (levels !== null && levels.some((l) => l > 0)) {
    const data = encodeGlow(levels);
    // Larger than the service reads: it would refuse the whole picture.
    if (data.length > MAX_BYTES) return null;
    const chunk = new Uint8Array(12 + data.length);
    const view = new DataView(chunk.buffer);
    view.setUint32(0, data.length);
    chunk.set(CHUNK, 4);
    chunk.set(data, 8);
    view.setUint32(8 + data.length, crc32(chunk.subarray(4, 8 + data.length)));
    parts.push(chunk);
  }
  parts.push(png.subarray(last.start, last.end));
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

const PNG_DATA_URL = 'data:image/png;base64,';

/** A PNG `data:` URL's bytes, or null for anything else. */
export function bytesOfDataUrl(url: string): Uint8Array | null {
  if (!url.startsWith(PNG_DATA_URL)) return null;
  try {
    const raw = atob(url.slice(PNG_DATA_URL.length));
    const out = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
    return out;
  } catch {
    return null;
  }
}

export function dataUrlOf(png: Uint8Array): string {
  let raw = '';
  for (let i = 0; i < png.length; i += 0x8000) {
    raw += String.fromCharCode(...png.subarray(i, i + 0x8000));
  }
  return PNG_DATA_URL + btoa(raw);
}

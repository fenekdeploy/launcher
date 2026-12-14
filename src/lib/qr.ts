// QR codes drawn by the site and the launcher (stage 4: the link to a server's page for its
// owner to print or show in a video). No library: a short link only needs byte mode,
// error correction level M or H and versions 1–10, so this follows the QR code standard
// (ISO/IEC 18004) for exactly that and nothing more. Level H restores 30% of the code,
// which leaves room for our logo in its middle. The result is a grid of modules
// and an SVG made of plain squares; src/lib/qr.test.ts checks it against matrices from
// an independent encoder.

// Object.hasOwn needs Chrome 93: the site's scripts still run on Chrome 85.
const hasOwn = (obj: object, key: PropertyKey): boolean =>
  Object.prototype.hasOwnProperty.call(obj, key);

/** Dark (true) and light modules, row by row, without the quiet zone. */
export type QrMatrix = boolean[][];

/** How much of a code can be lost and restored: M about 15%, H about 30%. */
export type QrLevel = 'M' | 'H';

/** The longest text a code here holds, in UTF-8 bytes (version 10, level M). */
export const QR_MAX_BYTES = 213;
/** The same at level H. */
export const QR_MAX_BYTES_H = 119;
const MAX_VERSION = 10;
// Error correction codewords in each block and the number of blocks, by version, and the
// level's bits in the format information.
const LEVELS: Record<QrLevel, { ecc: number[]; blocks: number[]; bits: number }> = {
  M: {
    ecc: [0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26],
    blocks: [0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5],
    bits: 0,
  },
  H: {
    ecc: [0, 17, 28, 22, 16, 22, 28, 26, 26, 24, 28],
    blocks: [0, 1, 1, 2, 4, 4, 4, 5, 6, 8, 8],
    bits: 2,
  },
};

function rawModules(version: number): number {
  let modules = (16 * version + 128) * version + 64;
  if (version >= 2) {
    const aligns = Math.floor(version / 7) + 2;
    modules -= (25 * aligns - 10) * aligns - 55;
    if (version >= 7) modules -= 36;
  }
  return modules;
}

function dataCodewords(version: number, level: QrLevel): number {
  const { ecc, blocks } = LEVELS[level];
  return Math.floor(rawModules(version) / 8) - (ecc[version] ?? 0) * (blocks[version] ?? 0);
}

function capacityBits(version: number, bytes: number): number {
  return 4 + (version <= 9 ? 8 : 16) + 8 * bytes;
}

/** Multiplies in GF(2^8) with the code's polynomial 0x11D. */
function multiply(x: number, y: number): number {
  let z = 0;
  for (let i = 7; i >= 0; i--) {
    z = (z << 1) ^ ((z >>> 7) * 0x11d);
    z ^= ((y >>> i) & 1) * x;
  }
  return z & 0xff;
}

function divisorOf(degree: number): number[] {
  const result = new Array<number>(degree).fill(0);
  result[degree - 1] = 1;
  let root = 1;
  for (let i = 0; i < degree; i++) {
    for (let j = 0; j < degree; j++) {
      result[j] = multiply(result[j] ?? 0, root);
      if (j + 1 < degree) result[j] = (result[j] ?? 0) ^ (result[j + 1] ?? 0);
    }
    root = multiply(root, 0x02);
  }
  return result;
}

function remainderOf(data: number[], divisor: number[]): number[] {
  const result = new Array<number>(divisor.length).fill(0);
  for (const byte of data) {
    const factor = byte ^ (result.shift() ?? 0);
    result.push(0);
    divisor.forEach((coefficient, i) => {
      result[i] = (result[i] ?? 0) ^ multiply(coefficient, factor);
    });
  }
  return result;
}

/** The data codewords: byte mode, its count, the bytes, the terminator and the padding. */
function codewordsOf(bytes: Uint8Array, version: number, level: QrLevel): number[] {
  const bits: number[] = [];
  const put = (value: number, length: number) => {
    for (let i = length - 1; i >= 0; i--) bits.push((value >>> i) & 1);
  };
  put(0b0100, 4);
  put(bytes.length, version <= 9 ? 8 : 16);
  for (const byte of bytes) put(byte, 8);
  const room = dataCodewords(version, level) * 8;
  put(0, Math.min(4, room - bits.length));
  put(0, (8 - (bits.length % 8)) % 8);
  for (let pad = 0xec; bits.length < room; pad ^= 0xec ^ 0x11) put(pad, 8);
  const out: number[] = [];
  for (let i = 0; i < bits.length; i += 8) {
    out.push(bits.slice(i, i + 8).reduce((byte, bit) => (byte << 1) | bit, 0));
  }
  return out;
}

/** The data split into blocks, each with its error correction, then interleaved. */
function withCorrection(data: number[], version: number, level: QrLevel): number[] {
  const blocks = LEVELS[level].blocks[version] ?? 1;
  const ecc = LEVELS[level].ecc[version] ?? 0;
  const raw = Math.floor(rawModules(version) / 8);
  const short = blocks - (raw % blocks);
  const shortLength = Math.floor(raw / blocks);
  const divisor = divisorOf(ecc);
  const parts: number[][] = [];
  for (let i = 0, k = 0; i < blocks; i++) {
    const length = shortLength - ecc + (i < short ? 0 : 1);
    const part = data.slice(k, k + length);
    k += length;
    const correction = remainderOf(part, divisor);
    if (i < short) part.push(0);
    parts.push(part.concat(correction));
  }
  const out: number[] = [];
  for (let i = 0; i < (parts[0]?.length ?? 0); i++) {
    parts.forEach((part, j) => {
      // The short blocks' placeholder byte is not sent.
      if (i !== shortLength - ecc || j >= short) out.push(part[i] ?? 0);
    });
  }
  return out;
}

function alignmentsOf(version: number): number[] {
  if (version === 1) return [];
  const count = Math.floor(version / 7) + 2;
  const size = version * 4 + 17;
  const step = Math.floor((version * 8 + count * 3 + 5) / (count * 4 - 4)) * 2;
  const out = [6];
  for (let position = size - 7; out.length < count; position -= step) out.splice(1, 0, position);
  return out;
}

class Grid {
  readonly size: number;
  readonly modules: boolean[][];
  readonly fixed: boolean[][];
  readonly version: number;

  constructor(version: number) {
    this.version = version;
    this.size = version * 4 + 17;
    this.modules = Array.from({ length: this.size }, () =>
      new Array<boolean>(this.size).fill(false),
    );
    this.fixed = Array.from({ length: this.size }, () => new Array<boolean>(this.size).fill(false));
  }

  set(x: number, y: number, dark: boolean): void {
    const row = this.modules[y];
    const fixed = this.fixed[y];
    if (!row || !fixed) return;
    row[x] = dark;
    fixed[x] = true;
  }

  patterns(): void {
    const size = this.size;
    for (let i = 0; i < size; i++) {
      this.set(6, i, i % 2 === 0);
      this.set(i, 6, i % 2 === 0);
    }
    for (const [cx, cy] of [
      [3, 3],
      [size - 4, 3],
      [3, size - 4],
    ] as const) {
      for (let dy = -4; dy <= 4; dy++) {
        for (let dx = -4; dx <= 4; dx++) {
          const distance = Math.max(Math.abs(dx), Math.abs(dy));
          const x = cx + dx;
          const y = cy + dy;
          if (x >= 0 && x < size && y >= 0 && y < size)
            this.set(x, y, distance !== 2 && distance !== 4);
        }
      }
    }
    const aligns = alignmentsOf(this.version);
    const last = aligns.length - 1;
    aligns.forEach((ax, i) => {
      aligns.forEach((ay, j) => {
        if ((i === 0 && j === 0) || (i === 0 && j === last) || (i === last && j === 0)) return;
        for (let dy = -2; dy <= 2; dy++) {
          for (let dx = -2; dx <= 2; dx++) {
            this.set(ax + dx, ay + dy, Math.max(Math.abs(dx), Math.abs(dy)) !== 1);
          }
        }
      });
    });
    this.format(0, 'M');
    if (this.version >= 7) {
      let rem = this.version;
      for (let i = 0; i < 12; i++) rem = (rem << 1) ^ ((rem >>> 11) * 0x1f25);
      const bits = (this.version << 12) | rem;
      for (let i = 0; i < 18; i++) {
        const dark = ((bits >>> i) & 1) === 1;
        const a = size - 11 + (i % 3);
        const b = Math.floor(i / 3);
        this.set(a, b, dark);
        this.set(b, a, dark);
      }
    }
  }

  format(mask: number, level: QrLevel): void {
    const data = (LEVELS[level].bits << 3) | mask;
    let rem = data;
    for (let i = 0; i < 10; i++) rem = (rem << 1) ^ ((rem >>> 9) * 0x537);
    const bits = ((data << 10) | rem) ^ 0x5412;
    const bit = (i: number) => ((bits >>> i) & 1) === 1;
    const size = this.size;
    for (let i = 0; i <= 5; i++) this.set(8, i, bit(i));
    this.set(8, 7, bit(6));
    this.set(8, 8, bit(7));
    this.set(7, 8, bit(8));
    for (let i = 9; i < 15; i++) this.set(14 - i, 8, bit(i));
    for (let i = 0; i < 8; i++) this.set(size - 1 - i, 8, bit(i));
    for (let i = 8; i < 15; i++) this.set(8, size - 15 + i, bit(i));
    this.set(8, size - 8, true);
  }

  place(codewords: number[]): void {
    const size = this.size;
    let i = 0;
    for (let right = size - 1; right >= 1; right -= 2) {
      if (right === 6) right = 5;
      for (let vertical = 0; vertical < size; vertical++) {
        for (let j = 0; j < 2; j++) {
          const x = right - j;
          const upward = ((right + 1) & 2) === 0;
          const y = upward ? size - 1 - vertical : vertical;
          const row = this.modules[y];
          if (!row || this.fixed[y]?.[x] || i >= codewords.length * 8) continue;
          row[x] = (((codewords[i >>> 3] ?? 0) >>> (7 - (i & 7))) & 1) === 1;
          i++;
        }
      }
    }
  }

  mask(mask: number): void {
    for (let y = 0; y < this.size; y++) {
      const row = this.modules[y];
      if (!row) continue;
      for (let x = 0; x < this.size; x++) {
        if (this.fixed[y]?.[x]) continue;
        let flip: boolean;
        switch (mask) {
          case 0:
            flip = (x + y) % 2 === 0;
            break;
          case 1:
            flip = y % 2 === 0;
            break;
          case 2:
            flip = x % 3 === 0;
            break;
          case 3:
            flip = (x + y) % 3 === 0;
            break;
          case 4:
            flip = (Math.floor(x / 3) + Math.floor(y / 2)) % 2 === 0;
            break;
          case 5:
            flip = ((x * y) % 2) + ((x * y) % 3) === 0;
            break;
          case 6:
            flip = (((x * y) % 2) + ((x * y) % 3)) % 2 === 0;
            break;
          default:
            flip = (((x + y) % 2) + ((x * y) % 3)) % 2 === 0;
        }
        if (flip) row[x] = !row[x];
      }
    }
  }
}

const FINDER_LIKE = [
  [true, false, true, true, true, false, true, false, false, false, false],
  [false, false, false, false, true, false, true, true, true, false, true],
];

/** The standard's penalty for a masked grid: the lowest wins. */
export function penaltyOf(modules: QrMatrix): number {
  const size = modules.length;
  const at = (x: number, y: number) => modules[y]?.[x] === true;
  let penalty = 0;
  for (const across of [true, false]) {
    for (let a = 0; a < size; a++) {
      let run = 1;
      for (let b = 1; b <= size; b++) {
        const same = b < size && (across ? at(b, a) === at(b - 1, a) : at(a, b) === at(a, b - 1));
        if (same) {
          run++;
          continue;
        }
        if (run >= 5) penalty += 3 + (run - 5);
        run = 1;
      }
      for (let b = 0; b + 11 <= size; b++) {
        for (const pattern of FINDER_LIKE) {
          if (pattern.every((dark, k) => (across ? at(b + k, a) : at(a, b + k)) === dark)) {
            penalty += 40;
          }
        }
      }
    }
  }
  let dark = 0;
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      if (at(x, y)) dark++;
      if (
        x + 1 < size &&
        y + 1 < size &&
        at(x, y) === at(x + 1, y) &&
        at(x, y) === at(x, y + 1) &&
        at(x, y) === at(x + 1, y + 1)
      ) {
        penalty += 3;
      }
    }
  }
  const total = size * size;
  penalty += (Math.ceil(Math.abs(dark * 20 - total * 10) / total) - 1) * 10;
  return penalty;
}

/**
 * The code for a text (UTF-8, byte mode, level M unless asked), in the smallest version
 * that holds it and with the mask of the lowest penalty, or `mask` when given (for the
 * tests). Null when the text is empty, too long for the level ({@link QR_MAX_BYTES},
 * {@link QR_MAX_BYTES_H}) or not a string.
 */
export function qrOf(text: unknown, mask?: number, level: QrLevel = 'M'): QrMatrix | null {
  if (typeof text !== 'string' || text.length === 0) return null;
  if (!hasOwn(LEVELS, level)) return null;
  const bytes = new TextEncoder().encode(text);
  if (bytes.length > (level === 'H' ? QR_MAX_BYTES_H : QR_MAX_BYTES)) return null;
  let version = 1;
  while (
    version <= MAX_VERSION &&
    capacityBits(version, bytes.length) > dataCodewords(version, level) * 8
  )
    version++;
  if (version > MAX_VERSION) return null;
  const codewords = withCorrection(codewordsOf(bytes, version, level), version, level);
  const masks =
    mask !== undefined && Number.isInteger(mask) && mask >= 0 && mask <= 7
      ? [mask]
      : [0, 1, 2, 3, 4, 5, 6, 7];
  let best: QrMatrix | null = null;
  let bestPenalty = Infinity;
  for (const m of masks) {
    const grid = new Grid(version);
    grid.patterns();
    grid.place(codewords);
    grid.mask(m);
    grid.format(m, level);
    const penalty = masks.length === 1 ? 0 : penaltyOf(grid.modules);
    if (penalty < bestPenalty) {
      best = grid.modules;
      bestPenalty = penalty;
    }
  }
  return best;
}

/**
 * The middle square a logo covers, in modules: about a quarter of the code's side, as many
 * modules as keep it in the very middle, so with level H well under the 30% the code can
 * lose. Null when the code is too small to carry one.
 */
export function logoBoxOf(modules: number): { at: number; side: number } | null {
  if (modules < 21) return null;
  let side = Math.round(modules * 0.26);
  if ((modules - side) % 2 !== 0) side += 1;
  return { at: (modules - side) / 2, side };
}

/** A logo's SVG as a nested picture in a box; null when the text is not one SVG. */
function nestedLogoOf(logo: string, x: number, y: number, side: number): string | null {
  const open = /^\s*(?:<\?xml[^>]*\?>\s*)?<svg\b([^>]*)>/.exec(logo);
  const end = logo.lastIndexOf('</svg>');
  if (!open || end < 0 || logo.slice(end + 6).trim() !== '') return null;
  const viewBox = /\bviewBox="([0-9.\s-]+)"/.exec(open[1] ?? '');
  if (!viewBox) return null;
  // A logo is our own file (shared/brand/mark.svg), but nothing in it may run or fetch.
  const inner = logo.slice(open[0].length, end);
  if (/<script|<foreignObject|\bon[a-z]+\s*=|(?:href|src)\s*=\s*"(?!#)/i.test(inner)) return null;
  const n = (v: number) => String(Math.round(v * 1000) / 1000);
  return (
    `<svg x="${n(x)}" y="${n(y)}" width="${n(side)}" height="${n(side)}" ` +
    `viewBox="${viewBox[1] ?? ''}" shape-rendering="auto">${inner}</svg>`
  );
}

/**
 * An SVG of a code: one path of unit squares with a quiet zone of 4 modules, dark on
 * light whatever the page's theme (scanners need that), scaled to `size` px. With a
 * logo (an SVG text) the middle square ({@link logoBoxOf}) stays white and carries it:
 * give such a code level H.
 */
export function qrSvgOf(matrix: QrMatrix, size: number, title: string, logo?: string): string {
  const quiet = 4;
  const modules = matrix.length;
  const side = String(modules + quiet * 2);
  const box = logo === undefined ? null : logoBoxOf(modules);
  const nested =
    box && logo !== undefined
      ? nestedLogoOf(logo, box.at + quiet + 0.6, box.at + quiet + 0.6, box.side - 1.2)
      : null;
  const covered = (x: number, y: number) =>
    nested !== null &&
    box !== null &&
    x >= box.at &&
    x < box.at + box.side &&
    y >= box.at &&
    y < box.at + box.side;
  let path = '';
  matrix.forEach((row, y) => {
    row.forEach((dark, x) => {
      if (dark && !covered(x, y)) path += `M${String(x + quiet)} ${String(y + quiet)}h1v1h-1z`;
    });
  });
  const name = title.replace(/[<>&"']/g, (c) => `&#${String(c.charCodeAt(0))};`);
  const px = String(size);
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${side} ${side}" width="${px}" ` +
    `height="${px}" shape-rendering="crispEdges" role="img" aria-label="${name}">` +
    `<title>${name}</title><rect width="${side}" height="${side}" fill="#ffffff"/>` +
    `<path d="${path}" fill="#000000"/>${nested ?? ''}</svg>`
  );
}

// A trophy built from its game item's picture: the picture's pixels, the model
// hanging on a hip or carried on the back, its texture and the card's picture. The mod
// builds the same (`Trophies.java`). Without the launcher's own calls, so that the site's
// pages build them too.
import { loadImage } from '../skins/textures';

/** The largest icon side used; a larger one is drawn smaller. */
const MAX_SIDE = 16;
/** The most boxes a model may have (as the mod's). */
const MAX_BOXES = 64;
/** The side of a built trophy's texture. */
const TEX = 64;
/** Where the plain colours sit in it: strap leather, chain, ring gold. */
const LEATHER_U = 48;
const CHAIN_U = 52;
const GOLD_U = 56;
const COLOURS: [number, string][] = [
  [LEATHER_U, '#7a5230'],
  [CHAIN_U, '#a8a8b4'],
  [GOLD_U, '#e6b43c'],
];

/** An icon's pixels, at most [`MAX_SIDE`] a side. */
export interface Pixels {
  width: number;
  height: number;
  rgba: Uint8ClampedArray;
  canvas: HTMLCanvasElement;
}

const pixelsOf = new Map<string, Promise<Pixels>>();

/** The pixels of an icon (`data:` URL), read once. */
export function iconPixels(src: string): Promise<Pixels> {
  let asked = pixelsOf.get(src);
  if (asked === undefined) {
    asked = loadImage(src).then((image) => {
      const scale = Math.min(1, MAX_SIDE / Math.max(image.width, image.height, 1));
      const width = Math.max(1, Math.round(image.width * scale));
      const height = Math.max(1, Math.round(image.height * scale));
      const canvas = document.createElement('canvas');
      canvas.width = width;
      canvas.height = height;
      const g = canvas.getContext('2d');
      if (g === null) throw new Error('canvas');
      g.imageSmoothingEnabled = false;
      g.drawImage(image, 0, 0, width, height);
      return { width, height, rgba: g.getImageData(0, 0, width, height).data, canvas };
    });
    pixelsOf.set(src, asked);
    asked.catch(() => pixelsOf.delete(src));
  }
  return asked;
}

// The medal: our own picture, for an item whose icon is not known (as the mod's).
const MEDAL = [
  '..rr..bb..',
  '..rrr.bb..',
  '...rrbb...',
  '....rb....',
  '...yyyy...',
  '..yYYYYy..',
  '.yYyyyyYy.',
  '.yYyYYyYy.',
  '.yYyYYyYy.',
  '.yYyyyyYy.',
  '..yYYYYy..',
  '...yyyy...',
];
const MEDAL_COLOURS: Record<string, [number, number, number]> = {
  r: [0xc8, 0x42, 0x3a],
  b: [0x3a, 0x6e, 0xc8],
  y: [0xb8, 0x86, 0x2b],
  Y: [0xf2, 0xc9, 0x4c],
};

/** The medal's pixels. */
export function medalPixels(): Pixels {
  const height = MEDAL.length;
  const width = MEDAL[0]?.length ?? 0;
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const rgba = new Uint8ClampedArray(width * height * 4);
  MEDAL.forEach((row, y) => {
    for (let x = 0; x < row.length; x += 1) {
      const colour = MEDAL_COLOURS[row.charAt(x)];
      if (colour !== undefined) rgba.set([...colour, 255], (y * width + x) * 4);
    }
  });
  canvas.getContext('2d')?.putImageData(new ImageData(rgba, width, height), 0, 0);
  return { width, height, rgba, canvas };
}

const solid = (p: Pixels, x: number, y: number) => (p.rgba[(y * p.width + x) * 4 + 3] ?? 0) > 16;

type Vec = [number, number, number];
type Square = [number, number, number, number];
interface Box {
  bone: number;
  pivot: Vec;
  rot: Vec;
  from: Vec;
  to: Vec;
  uv: Square[];
}

const plain = (u: number): Square => [u + 1, 1, u + 3, 3];

/** A box around `centre` of `size`, turned by `roll`; faces east, west, up, down, south,
 * north (one for all, or six). */
function box(bone: number, centre: Vec, size: Vec, roll: number, ...faces: Square[]): Box {
  return {
    bone,
    pivot: centre,
    rot: [0, 0, roll],
    from: [-size[0] / 2, -size[1] / 2, -size[2] / 2],
    to: [size[0] / 2, size[1] / 2, size[2] / 2],
    uv: [0, 1, 2, 3, 4, 5].map((i) => (faces.length === 1 ? faces[0] : faces[i]) ?? [0, 0, 0, 0]),
  };
}

/** The icon one pixel (`depth`) deep, `side` wide, around its bone: a box for each
 * rectangle of solid pixels (runs of a row joined with the same run of the rows below). */
function pushOut(boxes: Box[], bone: number, p: Pixels, side: number, depth: number) {
  const s = side / Math.max(p.width, p.height);
  const used = new Array<boolean>(p.width * p.height).fill(false);
  const free = (x: number, y: number) => solid(p, x, y) && !used[y * p.width + x];
  const sameRun = (x0: number, x1: number, y: number) => {
    // The row's run is wider: it makes its own box.
    if ((x0 > 0 && free(x0 - 1, y)) || (x1 < p.width && free(x1, y))) return false;
    for (let x = x0; x < x1; x += 1) if (!free(x, y)) return false;
    return true;
  };
  for (let y = 0; y < p.height && boxes.length < MAX_BOXES; y += 1) {
    let x = 0;
    while (x < p.width && boxes.length < MAX_BOXES) {
      if (!free(x, y)) {
        x += 1;
        continue;
      }
      const x0 = x;
      while (x < p.width && free(x, y)) x += 1;
      const x1 = x;
      let y1 = y + 1;
      while (y1 < p.height && sameRun(x0, x1, y1)) y1 += 1;
      for (let yy = y; yy < y1; yy += 1) {
        for (let xx = x0; xx < x1; xx += 1) used[yy * p.width + xx] = true;
      }
      const hw = ((x1 - x0) / 2) * s;
      const hh = ((y1 - y) / 2) * s;
      boxes.push({
        bone,
        pivot: [-((x0 + x1) / 2 - p.width / 2) * s, (p.height / 2 - (y + y1) / 2) * s, 0],
        rot: [0, 0, 0],
        from: [-hw, -hh, -depth / 2],
        to: [hw, hh, depth / 2],
        // East, west, up, down, south (the back, mirrored), north (the front).
        uv: [
          [x0, y, x0 + 1, y1],
          [x1 - 1, y, x1, y1],
          [x0, y, x1, y + 1],
          [x0, y1 - 1, x1, y1],
          [x1, y, x0, y1],
          [x0, y, x1, y1],
        ],
      });
    }
  }
}

const bone = (parent: number | null, pivot: Vec, roll: number) => ({
  attach: 'body',
  parent,
  pivot,
  rot: [0, 0, roll],
});

/** A built trophy's model, as the mod builds it: on the back the icon one pixel deep,
 * slanted, on a strap across the chest; on a hip a block (`block`) as a small cube on a
 * chain, anything else as a charm on a ring. +x is the player's left. */
export function trophyModel(
  p: Pixels,
  place: 'back' | 'hip_right' | 'hip_left',
  block: boolean,
): unknown {
  const boxes: Box[] = [];
  const bones = [bone(null, [0, 0, 0], 0)];
  if (place === 'back') {
    // Out past a cape, as a cosmetic for the back is.
    bones.push(bone(0, [-0.5, -4.5, 3.6], -0.35));
    boxes.push(box(0, [0.2, -5.2, -2.45], [0.9, 12.8, 0.3], -0.63, plain(LEATHER_U)));
    boxes.push(box(0, [0.2, -5.2, 2.45], [0.9, 12.8, 0.3], 0.63, plain(LEATHER_U)));
    pushOut(boxes, 1, p, 7, 0.45);
  } else {
    const x = place === 'hip_left' ? 2.9 : -2.9;
    boxes.push(box(0, [x, -10.6, -2.55], [0.3, 0.9, 0.3], 0, plain(CHAIN_U)));
    if (block) {
      boxes.push(box(0, [x, -11.25, -2.55], [0.6, 0.3, 0.3], 0, plain(CHAIN_U)));
      // A low block (a sensor, a slab) leaves the top of its side's picture empty.
      const first = p.rgba.findIndex((a, i) => i % 4 === 3 && a > 16);
      const empty = first < 0 ? 0 : Math.floor(first / 4 / p.width);
      const low = Math.min(Math.floor((empty * MAX_SIDE) / p.height), MAX_SIDE - 1);
      const tall = (2 * (MAX_SIDE - low)) / MAX_SIDE;
      const side: Square = [0, low, MAX_SIDE, MAX_SIDE];
      const top: Square = [MAX_SIDE, 0, 2 * MAX_SIDE, MAX_SIDE];
      const front: Square = [MAX_SIDE, low, 0, MAX_SIDE];
      boxes.push(
        box(0, [x, -11.4 - tall / 2, -2.75], [2, tall, 2], 0, side, side, top, top, side, front),
      );
    } else {
      boxes.push(box(0, [x, -10.3, -2.4], [1.4, 0.3, 0.3], 0, plain(GOLD_U)));
      bones.push(bone(0, [x, -12.4, -2.7], 0));
      pushOut(boxes, 1, p, 2.4, 0.4);
    }
  }
  return { v: 1, tex: [TEX, TEX], bones, boxes };
}

/** A built trophy's texture: the icon (a block's side), a block's top beside it, the
 * plain colours. */
export function trophyTexture(icon: Pixels, top: Pixels | null): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  canvas.width = TEX;
  canvas.height = TEX;
  const g = canvas.getContext('2d');
  if (g === null) return canvas;
  g.imageSmoothingEnabled = false;
  const fit = (p: Pixels, u: number) => {
    // A block's faces fill their 16 px square, as the mod's do.
    const side = top === null ? p.width : MAX_SIDE;
    g.drawImage(p.canvas, u, 0, side, top === null ? p.height : MAX_SIDE);
  };
  fit(icon, 0);
  fit(top ?? icon, MAX_SIDE);
  for (const [u, colour] of COLOURS) {
    g.fillStyle = colour;
    g.fillRect(u, 0, 4, 4);
  }
  return canvas;
}

/** The card's picture of a trophy: the icon tilted, with its depth below it. */
export function trophyPicture(p: Pixels): string {
  const canvas = document.createElement('canvas');
  canvas.width = 96;
  canvas.height = 96;
  const g = canvas.getContext('2d');
  if (g === null) return '';
  const px = 64 / Math.max(p.width, p.height);
  g.imageSmoothingEnabled = false;
  g.translate(48, 46);
  g.rotate(-0.18);
  g.translate((-p.width * px) / 2, (-p.height * px) / 2);
  g.filter = 'brightness(0.55)';
  for (let d = 4; d > 0; d -= 1) {
    g.drawImage(p.canvas, d * 1.2, d * 1.2, p.width * px, p.height * px);
  }
  g.filter = 'none';
  g.drawImage(p.canvas, 0, 0, p.width * px, p.height * px);
  return canvas.toDataURL('image/png');
}

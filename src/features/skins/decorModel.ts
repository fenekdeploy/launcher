// A 3D cosmetic's model, the same JSON and arithmetic as the mod's
// `DecorModel` (mod/core), so an item stands on the stage as it does in the game.
// Space: pixels, y up, the player facing -z; every bone hangs from a part of the
// player (its pivot: the neck for the head and body, the shoulder for an arm).

export type DecorPart = 'head' | 'body' | 'rightArm' | 'leftArm';

const PARTS: Record<string, DecorPart> = {
  head: 'head',
  body: 'body',
  right_arm: 'rightArm',
  left_arm: 'leftArm',
};

const MAX_BONES = 32;
const MAX_BOXES = 64;
const MAX_KEYS = 512;
const MAX_REACH = 64;
const MAX_TURN = 7;

type Vec3 = [number, number, number];
type Square = [number, number, number, number];

interface Bone {
  parent: number;
  part: DecorPart;
  pivot: Vec3;
  rot: Vec3;
}

interface Box {
  bone: number;
  pivot: Vec3;
  rot: Vec3;
  from: Vec3;
  to: Vec3;
  /** East, west, up, down, south, north: a texture square each, or null. */
  uv: (Square | null)[];
}

interface Track {
  bone: number;
  rotation: boolean;
  /** Per key: time, x, y, z, smooth (1) or straight (0). */
  keys: number[][];
}

export interface DecorModel {
  tex: [number, number];
  bones: Bone[];
  boxes: Box[];
  length: number;
  tracks: Track[];
}

/** One face now: its part, four corners (x, y, z) round it, their texture spots
 * (0..1 of one frame) and its outward normal. */
export interface DecorFace {
  part: DecorPart;
  xyz: number[];
  uv: number[];
  normal: Vec3;
}

function num(v: unknown, limit: number): number {
  if (typeof v !== 'number' || !Number.isFinite(v) || v < -limit || v > limit) {
    throw new Error('number');
  }
  return v;
}

function vec(v: unknown, limit: number): Vec3 {
  if (!Array.isArray(v) || v.length !== 3) throw new Error('vec');
  return [num(v[0], limit), num(v[1], limit), num(v[2], limit)];
}

function list(v: unknown, min: number, max: number): unknown[] {
  if (!Array.isArray(v) || v.length < min || v.length > max) throw new Error('list');
  return v;
}

function obj(v: unknown): Record<string, unknown> {
  if (typeof v !== 'object' || v === null || Array.isArray(v)) throw new Error('object');
  return v as Record<string, unknown>;
}

function int(v: unknown, min: number, max: number): number {
  if (typeof v !== 'number' || !Number.isInteger(v) || v < min || v > max) throw new Error('int');
  return v;
}

/** A texture spot: from 0 to the texture's side. */
function spot(v: unknown, max: number): number {
  const n = num(v, max);
  if (n < 0) throw new Error('spot');
  return n;
}

/** A model from the service's JSON, or null if anything in it breaks the rules. */
export function parseDecorModel(json: unknown): DecorModel | null {
  try {
    const root = obj(json);
    if (root.v !== 1) return null;
    const tex = list(root.tex, 2, 2);
    const width = int(tex[0], 1, 4096);
    const height = int(tex[1], 1, 4096);
    if (width !== height) return null;
    const bones: Bone[] = list(root.bones, 1, MAX_BONES).map((raw, i) => {
      const b = obj(raw);
      const parent = b.parent === null || b.parent === undefined ? -1 : int(b.parent, -1, i - 1);
      const part = typeof b.attach === 'string' ? PARTS[b.attach] : undefined;
      if (part === undefined) throw new Error('attach');
      return { parent, part, pivot: vec(b.pivot, MAX_REACH), rot: vec(b.rot, MAX_TURN) };
    });
    for (const b of bones) {
      if (b.parent >= 0 && bones[b.parent]?.part !== b.part) return null;
    }
    const boxes: Box[] = list(root.boxes, 1, MAX_BOXES).map((raw) => {
      const b = obj(raw);
      const uv = list(b.uv, 6, 6).map((face): Square | null => {
        if (face === null) return null;
        const s = list(face, 4, 4);
        return [spot(s[0], width), spot(s[1], height), spot(s[2], width), spot(s[3], height)];
      });
      return {
        bone: int(b.bone, 0, bones.length - 1),
        pivot: vec(b.pivot, MAX_REACH),
        rot: vec(b.rot, MAX_TURN),
        from: vec(b.from, MAX_REACH),
        to: vec(b.to, MAX_REACH),
        uv,
      };
    });
    let length = 0;
    let tracks: Track[] = [];
    if (root.anim !== undefined && root.anim !== null) {
      const anim = obj(root.anim);
      length = num(anim.length, 60);
      if (!(length > 0)) return null;
      let count = 0;
      tracks = list(anim.tracks, 0, MAX_KEYS).map((raw) => {
        const t = obj(raw);
        if (t.ch !== 'rot' && t.ch !== 'pos') throw new Error('channel');
        const rotation = t.ch === 'rot';
        const limit = rotation ? MAX_TURN : MAX_REACH;
        const keys = list(t.keys, 1, MAX_KEYS);
        count += keys.length;
        if (count > MAX_KEYS) throw new Error('keys');
        let last = -1;
        return {
          bone: int(t.bone, 0, bones.length - 1),
          rotation,
          keys: keys.map((k) => {
            const key = list(k, 5, 5);
            const time = num(key[0], 60);
            if (time < last || time > length) throw new Error('time');
            last = time;
            return [
              time,
              num(key[1], limit),
              num(key[2], limit),
              num(key[3], limit),
              num(key[4], 1),
            ];
          }),
        };
      });
    }
    return { tex: [width, height], bones, boxes, length, tracks };
  } catch {
    return null;
  }
}

/** One axis of a track at time t: held before the first key and after the last. */
function sample(keys: number[][], t: number, axis: number): number {
  const n = keys.length;
  const first = keys[0] ?? [0, 0, 0, 0, 0];
  const lastKey = keys[n - 1] ?? first;
  if (t <= (first[0] ?? 0)) return first[axis] ?? 0;
  if (t >= (lastKey[0] ?? 0)) return lastKey[axis] ?? 0;
  let i = 0;
  while (i + 1 < n && (keys[i + 1]?.[0] ?? 0) <= t) i++;
  const a = keys[i] ?? first;
  const b = keys[i + 1] ?? lastKey;
  const span = (b[0] ?? 0) - (a[0] ?? 0);
  const s = span <= 0 ? 1 : (t - (a[0] ?? 0)) / span;
  const p1 = a[axis] ?? 0;
  const p2 = b[axis] ?? 0;
  if (a[4] === 0 && b[4] === 0) return p1 + (p2 - p1) * s;
  const p0 = keys[Math.max(i - 1, 0)]?.[axis] ?? p1;
  const p3 = keys[Math.min(i + 2, n - 1)]?.[axis] ?? p2;
  const s2 = s * s;
  const s3 = s2 * s;
  return (
    0.5 *
    (2 * p1 +
      (-p0 + p2) * s +
      (2 * p0 - 5 * p1 + 4 * p2 - p3) * s2 +
      (-p0 + 3 * p1 - 3 * p2 + p3) * s3)
  );
}

// 3×4 matrices, row-major: [r00 r01 r02 tx, r10 r11 r12 ty, r20 r21 r22 tz].
type Matrix = number[];

const identity = (): Matrix => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0];

function translate(m: Matrix, x: number, y: number, z: number) {
  for (let row = 0; row < 3; row++) {
    const o = row * 4;
    m[o + 3] = (m[o + 3] ?? 0) + (m[o] ?? 0) * x + (m[o + 1] ?? 0) * y + (m[o + 2] ?? 0) * z;
  }
}

/** Turns by Z, then Y, then X (the matrix Rz·Ry·Rx), as Blockbench does. */
function rotate(m: Matrix, x: number, y: number, z: number) {
  if (x === 0 && y === 0 && z === 0) return;
  const [cx, sx, cy, sy, cz, sz] = [
    Math.cos(x),
    Math.sin(x),
    Math.cos(y),
    Math.sin(y),
    Math.cos(z),
    Math.sin(z),
  ];
  const r = [
    cz * cy,
    cz * sy * sx - sz * cx,
    cz * sy * cx + sz * sx,
    sz * cy,
    sz * sy * sx + cz * cx,
    sz * sy * cx - cz * sx,
    -sy,
    cy * sx,
    cy * cx,
  ];
  for (let row = 0; row < 3; row++) {
    const o = row * 4;
    const [a, b, c] = [m[o] ?? 0, m[o + 1] ?? 0, m[o + 2] ?? 0];
    for (let col = 0; col < 3; col++) {
      m[o + col] = a * (r[col] ?? 0) + b * (r[3 + col] ?? 0) + c * (r[6 + col] ?? 0);
    }
  }
}

function apply(m: Matrix, p: Vec3, w: number): Vec3 {
  const out: Vec3 = [0, 0, 0];
  for (let row = 0; row < 3; row++) {
    const o = row * 4;
    out[row] =
      (m[o] ?? 0) * p[0] + (m[o + 1] ?? 0) * p[1] + (m[o + 2] ?? 0) * p[2] + (m[o + 3] ?? 0) * w;
  }
  return out;
}

// Corners of each face (east, west, up, down, south, north) as signs of x, y, z, in
// the order the texture's corners (u1 v1, u2 v1, u1 v2, u2 v2) go on them.
const CORNERS: Vec3[][] = [
  [
    [1, 1, 1],
    [1, 1, -1],
    [1, -1, 1],
    [1, -1, -1],
  ],
  [
    [-1, 1, -1],
    [-1, 1, 1],
    [-1, -1, -1],
    [-1, -1, 1],
  ],
  [
    [-1, 1, -1],
    [1, 1, -1],
    [-1, 1, 1],
    [1, 1, 1],
  ],
  [
    [-1, -1, 1],
    [1, -1, 1],
    [-1, -1, -1],
    [1, -1, -1],
  ],
  [
    [-1, 1, 1],
    [1, 1, 1],
    [-1, -1, 1],
    [1, -1, 1],
  ],
  [
    [1, 1, -1],
    [-1, 1, -1],
    [1, -1, -1],
    [-1, -1, -1],
  ],
];
const NORMALS: Vec3[] = [
  [1, 0, 0],
  [-1, 0, 0],
  [0, 1, 0],
  [0, -1, 0],
  [0, 0, 1],
  [0, 0, -1],
];
/** The order the corners are drawn in: round the face. */
const LOOP = [0, 2, 3, 1];

/** Every face of the item at this moment (`seconds` since anything, looping). */
export function decorFaces(model: DecorModel, seconds: number): DecorFace[] {
  const t = model.length > 0 ? seconds % model.length : 0;
  const bones: Matrix[] = [];
  model.bones.forEach((bone, i) => {
    const add = [0, 0, 0, 0, 0, 0];
    for (const track of model.tracks) {
      if (track.bone !== i) continue;
      const at = track.rotation ? 0 : 3;
      for (let a = 0; a < 3; a++) add[at + a] = (add[at + a] ?? 0) + sample(track.keys, t, a + 1);
    }
    const m = bone.parent < 0 ? identity() : [...(bones[bone.parent] ?? identity())];
    translate(
      m,
      bone.pivot[0] + (add[3] ?? 0),
      bone.pivot[1] + (add[4] ?? 0),
      bone.pivot[2] + (add[5] ?? 0),
    );
    rotate(
      m,
      bone.rot[0] + (add[0] ?? 0),
      bone.rot[1] + (add[1] ?? 0),
      bone.rot[2] + (add[2] ?? 0),
    );
    bones.push(m);
  });
  const [tw, th] = model.tex;
  const out: DecorFace[] = [];
  for (const box of model.boxes) {
    const part = model.bones[box.bone]?.part ?? 'head';
    const m = [...(bones[box.bone] ?? identity())];
    translate(m, ...box.pivot);
    rotate(m, ...box.rot);
    box.uv.forEach((square, f) => {
      if (square === null) return;
      const xyz: number[] = [];
      const uv: number[] = [];
      for (const c of LOOP) {
        const sign = CORNERS[f]?.[c] ?? [1, 1, 1];
        const corner: Vec3 = [0, 0, 0];
        for (let a = 0; a < 3; a++) {
          const lo = box.from[a] ?? 0;
          const hi = box.to[a] ?? 0;
          corner[a] = (sign[a] ?? 1) > 0 ? Math.max(lo, hi) : Math.min(lo, hi);
        }
        xyz.push(...apply(m, corner, 1));
        uv.push((c % 2 === 0 ? square[0] : square[2]) / tw, (c < 2 ? square[1] : square[3]) / th);
      }
      out.push({ part, xyz, uv, normal: apply(m, NORMALS[f] ?? [0, 0, 1], 0) });
    });
  }
  return out;
}

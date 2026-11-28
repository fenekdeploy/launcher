// Painting on the figure: which pixel of the texture is under the pointer. The
// character's boxes come from skinview3d (three.js); this reads only their matrices,
// vertices and texture coordinates, so it needs nothing of three.js itself and is
// tested with plain numbers.
import { type Layer, type PartName } from './layout';

/** A 4×4 matrix as three.js keeps it: 16 numbers, column by column. */
export type Matrix = ArrayLike<number>;

/** A box of the character as the picker sees it. */
export interface PickMesh {
  part: PartName;
  layer: Layer;
  /** Its matrix to world space. */
  world: Matrix;
  /** Vertices (x, y, z each) and texture coordinates (u, v each, v from below). */
  positions: ArrayLike<number>;
  uvs: ArrayLike<number>;
  /** Triangles as vertex numbers, or null for one triangle per three vertices. */
  index: ArrayLike<number> | null;
  /** Seen from both sides (the outer layer) or only from outside (the base). */
  doubleSided: boolean;
}

export interface Hit {
  part: PartName;
  layer: Layer;
  /** Along the pointer's ray, from the near plane (0) to the far one (1). */
  t: number;
  u: number;
  v: number;
}

type Vec3 = [number, number, number];

/** The inverse of a matrix, or null when it has none. */
export function invert(m: Matrix): number[] | null {
  const a = Array.from({ length: 16 }, (_, i) => m[i] ?? 0);
  const [a00, a01, a02, a03, a10, a11, a12, a13, a20, a21, a22, a23, a30, a31, a32, a33] = a as [
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
  ];
  const b00 = a00 * a11 - a01 * a10;
  const b01 = a00 * a12 - a02 * a10;
  const b02 = a00 * a13 - a03 * a10;
  const b03 = a01 * a12 - a02 * a11;
  const b04 = a01 * a13 - a03 * a11;
  const b05 = a02 * a13 - a03 * a12;
  const b06 = a20 * a31 - a21 * a30;
  const b07 = a20 * a32 - a22 * a30;
  const b08 = a20 * a33 - a23 * a30;
  const b09 = a21 * a32 - a22 * a31;
  const b10 = a21 * a33 - a23 * a31;
  const b11 = a22 * a33 - a23 * a32;
  const det = b00 * b11 - b01 * b10 + b02 * b09 + b03 * b08 - b04 * b07 + b05 * b06;
  if (!Number.isFinite(det) || Math.abs(det) < 1e-12) return null;
  const k = 1 / det;
  return [
    (a11 * b11 - a12 * b10 + a13 * b09) * k,
    (a02 * b10 - a01 * b11 - a03 * b09) * k,
    (a31 * b05 - a32 * b04 + a33 * b03) * k,
    (a22 * b04 - a21 * b05 - a23 * b03) * k,
    (a12 * b08 - a10 * b11 - a13 * b07) * k,
    (a00 * b11 - a02 * b08 + a03 * b07) * k,
    (a32 * b02 - a30 * b05 - a33 * b01) * k,
    (a20 * b05 - a22 * b02 + a23 * b01) * k,
    (a10 * b10 - a11 * b08 + a13 * b06) * k,
    (a01 * b08 - a00 * b10 - a03 * b06) * k,
    (a30 * b04 - a31 * b02 + a33 * b00) * k,
    (a21 * b02 - a20 * b04 - a23 * b00) * k,
    (a11 * b07 - a10 * b09 - a12 * b06) * k,
    (a00 * b09 - a01 * b07 + a02 * b06) * k,
    (a31 * b01 - a30 * b03 - a32 * b00) * k,
    (a20 * b03 - a21 * b01 + a22 * b00) * k,
  ];
}

/** A point through a matrix, divided by its w. */
export function transform(m: Matrix, p: Vec3): Vec3 {
  const e = (i: number) => m[i] ?? 0;
  const [x, y, z] = p;
  const w = e(3) * x + e(7) * y + e(11) * z + e(15);
  const d = w === 0 ? 1 : w;
  return [
    (e(0) * x + e(4) * y + e(8) * z + e(12)) / d,
    (e(1) * x + e(5) * y + e(9) * z + e(13)) / d,
    (e(2) * x + e(6) * y + e(10) * z + e(14)) / d,
  ];
}

/** The pointer's ray in world space, from a point on the screen (-1 to 1 each way,
 * y up) through the camera: its points on the near and far planes. */
export function rayOf(
  cameraWorld: Matrix,
  projectionInverse: Matrix,
  x: number,
  y: number,
): [Vec3, Vec3] {
  const near = transform(cameraWorld, transform(projectionInverse, [x, y, -1]));
  const far = transform(cameraWorld, transform(projectionInverse, [x, y, 1]));
  return [near, far];
}

const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];

/** How far in from a triangle's edges a hit is read, so a pointer on the line between
 * two faces still lands on a pixel of the face it hit. */
const INSET = 1e-3;

/** Every box the ray goes through, nearest first, with the texture point it hit. */
export function hits(meshes: readonly PickMesh[], ray: [Vec3, Vec3]): Hit[] {
  const out: Hit[] = [];
  for (const mesh of meshes) {
    const inverse = invert(mesh.world);
    if (inverse === null) continue;
    const origin = transform(inverse, ray[0]);
    const dir = sub(transform(inverse, ray[1]), origin);
    const vertex = (n: number): Vec3 => [
      mesh.positions[n * 3] ?? 0,
      mesh.positions[n * 3 + 1] ?? 0,
      mesh.positions[n * 3 + 2] ?? 0,
    ];
    const count = mesh.index === null ? Math.floor(mesh.positions.length / 3) : mesh.index.length;
    let best: Hit | null = null;
    for (let i = 0; i + 2 < count; i += 3) {
      const ia = mesh.index === null ? i : (mesh.index[i] ?? 0);
      const ib = mesh.index === null ? i + 1 : (mesh.index[i + 1] ?? 0);
      const ic = mesh.index === null ? i + 2 : (mesh.index[i + 2] ?? 0);
      const a = vertex(ia);
      const e1 = sub(vertex(ib), a);
      const e2 = sub(vertex(ic), a);
      const p = cross(dir, e2);
      const det = dot(e1, p);
      // From behind, a one-sided face is not seen.
      if (Math.abs(det) < 1e-12 || (!mesh.doubleSided && det < 0)) continue;
      const k = 1 / det;
      const s = sub(origin, a);
      const bu = dot(s, p) * k;
      if (bu < 0 || bu > 1) continue;
      const q = cross(s, e1);
      const bv = dot(dir, q) * k;
      if (bv < 0 || bu + bv > 1) continue;
      const t = dot(e2, q) * k;
      if (t < 0 || t > 1 || (best !== null && t >= best.t)) continue;
      // Pulled a little towards the triangle's middle.
      const wu = bu * (1 - 3 * INSET) + INSET;
      const wv = bv * (1 - 3 * INSET) + INSET;
      const wa = 1 - wu - wv;
      const uv = (n: number, c: 0 | 1) => mesh.uvs[n * 2 + c] ?? 0;
      best = {
        part: mesh.part,
        layer: mesh.layer,
        t,
        u: wa * uv(ia, 0) + wu * uv(ib, 0) + wv * uv(ic, 0),
        v: wa * uv(ia, 1) + wu * uv(ib, 1) + wv * uv(ic, 1),
      };
    }
    if (best !== null) out.push(best);
  }
  return out.sort((a, b) => a.t - b.t);
}

/** The texture pixel of a hit on a texture `size` pixels square. */
export function texel(hit: Hit, size: number): [number, number] {
  const x = Math.min(size - 1, Math.max(0, Math.floor(hit.u * size)));
  const y = Math.min(size - 1, Math.max(0, Math.floor((1 - hit.v) * size)));
  return [x, y];
}

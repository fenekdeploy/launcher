// Where every part of a skin lies on its texture (the 64×64 layout and its HD
// sizes), face by face, for the editor: which pixel belongs to which part, layer and
// face, and which pixel is its mirror image on the other side of the figure.

export const PART_NAMES = ['head', 'body', 'rightArm', 'leftArm', 'rightLeg', 'leftLeg'] as const;
export type PartName = (typeof PART_NAMES)[number];

export const LAYERS = ['base', 'outer'] as const;
export type Layer = (typeof LAYERS)[number];

/** A box's faces as the texture names them: "right" is the player's right side. */
export const FACE_NAMES = ['top', 'bottom', 'right', 'front', 'left', 'back'] as const;
export type FaceName = (typeof FACE_NAMES)[number];

/** The sizes the editor opens and saves. */
export const EDITOR_SIZES = [64, 128, 256] as const;
export type EditorSize = (typeof EDITOR_SIZES)[number];

export function isEditorSize(value: number): value is EditorSize {
  return (EDITOR_SIZES as readonly number[]).includes(value);
}

/** One face of one box, in pixels of a texture of this layout's size. */
export interface Face {
  part: PartName;
  layer: Layer;
  face: FaceName;
  x: number;
  y: number;
  w: number;
  h: number;
}

/** A pixel's place on the figure. */
export interface Place {
  face: Face;
  /** Within the face, from its top left corner. */
  fx: number;
  fy: number;
}

interface Box {
  part: PartName;
  layer: Layer;
  u: number;
  v: number;
  w: number;
  h: number;
  d: number;
}

/** Each box at 64 pixels: its corner on the texture and its width, height and depth. */
function boxes(slim: boolean): Box[] {
  const arm = slim ? 3 : 4;
  return [
    { part: 'head', layer: 'base', u: 0, v: 0, w: 8, h: 8, d: 8 },
    { part: 'body', layer: 'base', u: 16, v: 16, w: 8, h: 12, d: 4 },
    { part: 'rightArm', layer: 'base', u: 40, v: 16, w: arm, h: 12, d: 4 },
    { part: 'leftArm', layer: 'base', u: 32, v: 48, w: arm, h: 12, d: 4 },
    { part: 'rightLeg', layer: 'base', u: 0, v: 16, w: 4, h: 12, d: 4 },
    { part: 'leftLeg', layer: 'base', u: 16, v: 48, w: 4, h: 12, d: 4 },
    { part: 'head', layer: 'outer', u: 32, v: 0, w: 8, h: 8, d: 8 },
    { part: 'body', layer: 'outer', u: 16, v: 32, w: 8, h: 12, d: 4 },
    { part: 'rightArm', layer: 'outer', u: 40, v: 32, w: arm, h: 12, d: 4 },
    { part: 'leftArm', layer: 'outer', u: 48, v: 48, w: arm, h: 12, d: 4 },
    { part: 'rightLeg', layer: 'outer', u: 0, v: 32, w: 4, h: 12, d: 4 },
    { part: 'leftLeg', layer: 'outer', u: 0, v: 48, w: 4, h: 12, d: 4 },
  ];
}

/** A box's six faces on the texture, in the game's (and skinview3d's) order. */
function facesOf(box: Box): Omit<Face, 'part' | 'layer'>[] {
  const { u, v, w, h, d } = box;
  return [
    { face: 'top', x: u + d, y: v, w, h: d },
    { face: 'bottom', x: u + d + w, y: v, w, h: d },
    { face: 'right', x: u, y: v + d, w: d, h },
    { face: 'front', x: u + d, y: v + d, w, h },
    { face: 'left', x: u + d + w, y: v + d, w: d, h },
    { face: 'back', x: u + 2 * d + w, y: v + d, w, h },
  ];
}

/** The part on the other side of the figure. */
export function pairOf(part: PartName): PartName {
  switch (part) {
    case 'rightArm':
      return 'leftArm';
    case 'leftArm':
      return 'rightArm';
    case 'rightLeg':
      return 'leftLeg';
    case 'leftLeg':
      return 'rightLeg';
    default:
      return part;
  }
}

function mirrorFace(face: FaceName): FaceName {
  if (face === 'right') return 'left';
  if (face === 'left') return 'right';
  return face;
}

/** The faces of a skin texture of one size and arm width. */
export class Layout {
  readonly size: number;
  readonly slim: boolean;
  readonly faces: readonly Face[];
  /** For each pixel, its face's index in `faces`, or -1 where no face is. */
  private readonly owner: Int16Array;

  constructor(size: number, slim: boolean) {
    if (!Number.isInteger(size) || size < 64 || size % 64 !== 0) {
      throw new RangeError('a skin is 64 pixels wide or a multiple of it');
    }
    this.size = size;
    this.slim = slim;
    const k = size / 64;
    const faces: Face[] = [];
    for (const box of boxes(slim)) {
      for (const f of facesOf(box)) {
        faces.push({
          part: box.part,
          layer: box.layer,
          face: f.face,
          x: f.x * k,
          y: f.y * k,
          w: f.w * k,
          h: f.h * k,
        });
      }
    }
    this.faces = faces;
    this.owner = new Int16Array(size * size).fill(-1);
    faces.forEach((f, index) => {
      for (let y = f.y; y < f.y + f.h; y++) {
        for (let x = f.x; x < f.x + f.w; x++) this.owner[y * size + x] = index;
      }
    });
  }

  /** Where a pixel is on the figure, or null for the texture's unused corners. */
  at(x: number, y: number): Place | null {
    if (!this.inside(x, y)) return null;
    const index = this.owner[y * this.size + x] ?? -1;
    const face = this.faces[index];
    if (face === undefined) return null;
    return { face, fx: x - face.x, fy: y - face.y };
  }

  /** The face of a part, layer and side. */
  face(part: PartName, layer: Layer, face: FaceName): Face {
    const found = this.faces.find((f) => f.part === part && f.layer === layer && f.face === face);
    if (found === undefined) throw new Error('every box has six faces');
    return found;
  }

  /** The pixel that mirrors this one across the figure's middle: the right arm's
   * front on the left arm's front, flipped, the head's right side on its left. */
  mirror(x: number, y: number): [number, number] | null {
    const place = this.at(x, y);
    if (place === null) return null;
    const f = place.face;
    const other = this.face(pairOf(f.part), f.layer, mirrorFace(f.face));
    return [other.x + (other.w - 1 - place.fx), other.y + place.fy];
  }

  /** Every pixel of a part and layer, as indexes into the texture. */
  pixelsOf(part: PartName, layer: Layer): number[] {
    const out: number[] = [];
    for (const f of this.faces) {
      if (f.part !== part || f.layer !== layer) continue;
      for (let y = f.y; y < f.y + f.h; y++) {
        for (let x = f.x; x < f.x + f.w; x++) out.push(y * this.size + x);
      }
    }
    return out;
  }

  /** Every pixel of a layer. */
  layerPixels(layer: Layer): number[] {
    return PART_NAMES.flatMap((part) => this.pixelsOf(part, layer));
  }

  inside(x: number, y: number): boolean {
    return (
      Number.isInteger(x) &&
      Number.isInteger(y) &&
      x >= 0 &&
      y >= 0 &&
      x < this.size &&
      y < this.size
    );
  }
}

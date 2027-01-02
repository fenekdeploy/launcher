// 3D cosmetics on the stage's character: each item's faces, as the mod
// draws them, hung on skinview3d's head, body and arms and moved by the item's
// animation. three.js is the copy skinview3d brings.
import type { BufferAttribute, BufferGeometry, CanvasTexture, Group, Mesh } from 'three';
import type { PlayerObject } from 'skinview3d';
import { type DecorModel, type DecorPart, decorFaces } from './decorModel';
import type { Frames } from './stage3d';

type Three = typeof import('three');

/** An item to show: its model and its texture's frames. */
export interface StageDecor {
  /** Changes when the item or its texture does. */
  key: string;
  model: DecorModel;
  frames: Frames;
}

const PARTS: readonly DecorPart[] = ['head', 'body', 'rightArm', 'leftArm'];

/** Where each part's pivot is in skinview3d's group for it: the body's group is at
 * its middle, six pixels below the neck. */
const OFFSET: Record<DecorPart, number> = { head: 0, body: 6, rightArm: 0, leftArm: 0 };

interface Shown {
  item: StageDecor;
  meshes: Map<DecorPart, { mesh: Mesh; position: BufferAttribute; normal: BufferAttribute }>;
  texture: CanvasTexture;
  frame: number;
}

/** The items on one character. */
export class DecorOnStage {
  private readonly three: Three;
  private readonly player: PlayerObject;
  private shown: Shown[] = [];

  constructor(three: Three, player: PlayerObject) {
    this.three = three;
    this.player = player;
  }

  /** Shows these items; ones already shown stay as they are. */
  set(items: readonly StageDecor[]) {
    const keep = new Set(items.map((i) => i.key));
    for (const s of this.shown.filter((s) => !keep.has(s.item.key))) this.drop(s);
    this.shown = this.shown.filter((s) => keep.has(s.item.key));
    for (const item of items) {
      if (!this.shown.some((s) => s.item.key === item.key)) this.shown.push(this.make(item));
    }
  }

  /** Moves every item to where its animation puts it at `seconds`, in the frame due. */
  pose(seconds: number, frameOf: (frames: Frames) => number) {
    for (const s of this.shown) {
      const frame = frameOf(s.item.frames);
      if (frame !== s.frame) {
        const canvas = s.item.frames.frames[frame];
        if (canvas !== undefined) {
          s.texture.image = canvas;
          s.texture.needsUpdate = true;
          s.frame = frame;
        }
      }
      const at = new Map<DecorPart, number>();
      for (const face of decorFaces(s.item.model, seconds)) {
        const shown = s.meshes.get(face.part);
        if (shown === undefined) continue;
        const i = at.get(face.part) ?? 0;
        at.set(face.part, i + 1);
        for (let k = 0; k < 4; k++) {
          // skinview3d's player faces +z where the item's faces -z.
          shown.position.setXYZ(
            i * 4 + k,
            face.xyz[k * 3] ?? 0,
            (face.xyz[k * 3 + 1] ?? 0) + OFFSET[face.part],
            -(face.xyz[k * 3 + 2] ?? 0),
          );
          shown.normal.setXYZ(i * 4 + k, face.normal[0], face.normal[1], -face.normal[2]);
        }
      }
      for (const m of s.meshes.values()) {
        m.position.needsUpdate = true;
        m.normal.needsUpdate = true;
        m.mesh.geometry.computeBoundingSphere();
      }
    }
  }

  /** How high the shown items reach at rest, in the character's units from its neck; null with
   * none. */
  top(): number | null {
    let top: number | null = null;
    for (const { item } of this.shown) {
      for (const face of decorFaces(item.model, 0)) {
        for (let k = 1; k < 12; k += 3) {
          const y = face.xyz[k] ?? 0;
          if (top === null || y > top) top = y;
        }
      }
    }
    return top;
  }

  /** Bounding centre and radius of all shown decor meshes in `playerObject`'s local space. */
  bounds(): { center: [number, number, number]; radius: number } | null {
    if (this.shown.length === 0) return null;
    const T = this.three;
    this.player.updateMatrixWorld(true);
    const invPlayer = this.player.matrixWorld.clone().invert();
    const box = new T.Box3();
    const pt = new T.Vector3();
    let count = 0;
    for (const s of this.shown) {
      for (const { mesh, position } of s.meshes.values()) {
        const toPlayer = invPlayer.clone().multiply(mesh.matrixWorld);
        for (let i = 0; i < position.count; i += 1) {
          pt.fromBufferAttribute(position, i).applyMatrix4(toPlayer);
          box.expandByPoint(pt);
          count += 1;
        }
      }
    }
    if (count === 0 || box.isEmpty()) return null;
    const center = new T.Vector3();
    const size = new T.Vector3();
    box.getCenter(center);
    box.getSize(size);
    const radius = Math.max(size.length() * 0.5, 1.5);
    return { center: [center.x, center.y, center.z], radius };
  }

  dispose() {
    for (const s of this.shown) this.drop(s);
    this.shown = [];
  }

  private make(item: StageDecor): Shown {
    const T = this.three;
    const first = item.frames.frames[0];
    const texture = new T.CanvasTexture(first ?? document.createElement('canvas'));
    texture.magFilter = T.NearestFilter;
    texture.minFilter = T.NearestFilter;
    texture.flipY = false;
    const material = new T.MeshStandardMaterial({
      map: texture,
      transparent: true,
      alphaTest: 1e-5,
      side: T.DoubleSide,
    });
    const faces = decorFaces(item.model, 0);
    const meshes: Shown['meshes'] = new Map();
    for (const part of PARTS) {
      const mine = faces.filter((f) => f.part === part);
      if (mine.length === 0) continue;
      const geometry: BufferGeometry = new T.BufferGeometry();
      const position = new T.BufferAttribute(new Float32Array(mine.length * 12), 3);
      const normal = new T.BufferAttribute(new Float32Array(mine.length * 12), 3);
      const uv = new T.BufferAttribute(new Float32Array(mine.flatMap((f) => f.uv)), 2);
      const index: number[] = [];
      mine.forEach((_, i) => {
        const o = i * 4;
        index.push(o, o + 1, o + 2, o, o + 2, o + 3);
      });
      geometry.setAttribute('position', position);
      geometry.setAttribute('normal', normal);
      geometry.setAttribute('uv', uv);
      geometry.setIndex(index);
      const mesh = new T.Mesh(geometry, material);
      mesh.frustumCulled = false;
      this.partGroup(part).add(mesh);
      meshes.set(part, { mesh, position, normal });
    }
    const shown: Shown = { item, meshes, texture, frame: 0 };
    return shown;
  }

  private drop(s: Shown) {
    for (const { mesh } of s.meshes.values()) {
      mesh.removeFromParent();
      mesh.geometry.dispose();
    }
    const material = s.meshes.values().next().value?.mesh.material;
    if (material !== undefined && !Array.isArray(material)) material.dispose();
    s.texture.dispose();
  }

  private partGroup(part: DecorPart): Group {
    return this.player.skin[part];
  }
}

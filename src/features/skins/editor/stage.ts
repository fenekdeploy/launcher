// The editor's figure: skinview3d's character, posed and turned for painting, and
// which texture pixel is under the pointer (pick.ts does the reading).
import type { SkinViewer } from 'skinview3d';
import { type Layer, PART_NAMES, type PartName } from './layout';
import { type Hit, type PickMesh, hits, rayOf } from './pick';

export const POSES = ['stand', 'tpose', 'walk'] as const;
export type Pose = (typeof POSES)[number];

export const EDITOR_VIEWS = ['front', 'back', 'side', 'top'] as const;
export type EditorView = (typeof EDITOR_VIEWS)[number];

type Library = typeof import('skinview3d');

/** The turn of each view: around y, then the tilt around x. */
const VIEWS: Record<EditorView, [number, number]> = {
  front: [0, 0],
  back: [Math.PI, 0],
  side: [Math.PI / 2, 0],
  top: [0, Math.PI / 2.4],
};

/** How far apart the parts move for "Move parts apart", in the model's pixels. */
const SPREAD: Record<PartName, [number, number, number]> = {
  head: [0, 3, 0],
  body: [0, 0, 0],
  rightArm: [-3, 0, 0],
  leftArm: [3, 0, 0],
  rightLeg: [-1.5, -3, 0],
  leftLeg: [1.5, -3, 0],
};

interface MeshLike {
  matrixWorld: { elements: ArrayLike<number> };
  geometry: {
    attributes: { position: { array: ArrayLike<number> }; uv: { array: ArrayLike<number> } };
    index: { array: ArrayLike<number> } | null;
  };
  visible: boolean;
}

export class EditorStage {
  private readonly lib: Library;
  private readonly viewer: SkinViewer;
  private pose: Pose = 'stand';
  private spread = false;
  private turn: [number, number] = [0, 0];
  private readonly onVisibility = () => {
    this.viewer.renderPaused = document.hidden;
  };

  private constructor(lib: Library, canvas: HTMLCanvasElement, width: number, height: number) {
    this.lib = lib;
    this.viewer = new lib.SkinViewer({ canvas, width, height, zoom: 0.8 });
    // The pointer paints; turning is the editor's own (a drag off the figure).
    this.viewer.controls.enableRotate = false;
    this.viewer.controls.enablePan = false;
    this.viewer.controls.enableZoom = true;
    this.viewer.autoRotate = false;
    document.addEventListener('visibilitychange', this.onVisibility);
  }

  /** Loads three.js; throws when WebGL does not start. */
  static async create(
    canvas: HTMLCanvasElement,
    width: number,
    height: number,
  ): Promise<EditorStage> {
    const lib = await import('skinview3d');
    return new EditorStage(lib, canvas, width, height);
  }

  /** The texture as it is now (a canvas the editor draws). */
  show(texture: HTMLCanvasElement, slim: boolean) {
    this.viewer.loadSkin(texture, { model: slim ? 'slim' : 'default' });
    this.applyPose();
  }

  setLayers(outer: boolean) {
    this.viewer.playerObject.skin.setOuterLayerVisible(outer);
  }

  setHidden(hidden: readonly PartName[]) {
    const skin = this.viewer.playerObject.skin;
    for (const part of PART_NAMES) skin[part].visible = !hidden.includes(part);
  }

  setView(view: EditorView) {
    this.turn = [...VIEWS[view]];
    this.viewer.resetCameraPose();
    this.applyTurn();
  }

  /** Turns the figure by a drag (or the arrow keys), in radians. */
  rotate(dy: number, dx: number) {
    this.turn = [this.turn[0] + dy, Math.max(-1.4, Math.min(1.4, this.turn[1] + dx))];
    this.applyTurn();
  }

  setPose(pose: Pose, moving: boolean) {
    this.pose = pose;
    const v = this.viewer;
    v.animation = pose === 'walk' ? new this.lib.WalkingAnimation() : null;
    if (v.animation !== null) v.animation.paused = !moving;
    this.applyPose();
  }

  setSpread(spread: boolean) {
    this.spread = spread;
    this.applyPose();
  }

  setSize(width: number, height: number) {
    this.viewer.setSize(width, height);
  }

  /** What is under a point of the canvas (0–1 across and down), nearest first. */
  under(x: number, y: number): Hit[] {
    const v = this.viewer;
    v.scene.updateMatrixWorld(true);
    v.camera.updateMatrixWorld(true);
    const ray = rayOf(
      v.camera.matrixWorld.elements,
      v.camera.projectionMatrixInverse.elements,
      x * 2 - 1,
      1 - y * 2,
    );
    const skin = v.playerObject.skin;
    const meshes: PickMesh[] = [];
    for (const part of PART_NAMES) {
      const body = skin[part];
      if (!body.visible) continue;
      for (const layer of ['base', 'outer'] as const satisfies readonly Layer[]) {
        const mesh = (layer === 'base' ? body.innerLayer : body.outerLayer) as unknown as MeshLike;
        if (!mesh.visible) continue;
        meshes.push({
          part,
          layer,
          world: mesh.matrixWorld.elements,
          positions: mesh.geometry.attributes.position.array,
          uvs: mesh.geometry.attributes.uv.array,
          index: mesh.geometry.index?.array ?? null,
          doubleSided: layer === 'outer',
        });
      }
    }
    return hits(meshes, ray);
  }

  dispose() {
    document.removeEventListener('visibilitychange', this.onVisibility);
    this.viewer.dispose();
  }

  private applyTurn() {
    const w = this.viewer.playerWrapper;
    w.rotation.set(this.turn[1], this.turn[0], 0);
  }

  private applyPose() {
    const skin = this.viewer.playerObject.skin;
    if (this.pose !== 'walk') skin.resetJoints();
    if (this.pose === 'tpose') {
      skin.rightArm.rotation.z = -Math.PI / 2;
      skin.leftArm.rotation.z = Math.PI / 2;
    }
    // The joints' places, moved apart or back, on top of the pose.
    const base: Record<PartName, [number, number, number]> = {
      head: [0, 0, 0],
      body: [0, -6, 0],
      rightArm: [-5, -2, 0],
      leftArm: [5, -2, 0],
      rightLeg: [-1.9, -12, -0.1],
      leftLeg: [1.9, -12, -0.1],
    };
    for (const part of PART_NAMES) {
      const [x, y, z] = base[part];
      const [sx, sy, sz] = this.spread ? SPREAD[part] : [0, 0, 0];
      skin[part].position.set(x + sx, y + sy, z + sz);
    }
  }
}

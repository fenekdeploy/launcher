// The 3D character (skinview3d on three.js, both bundled with the app: nothing is
// loaded from the network). Textures come in as canvases cut from the core's
// `data:` URLs; their frames change here by the wall clock, as in the game.
import type { PlayerAnimation, SkinViewer } from 'skinview3d';
import type { DecorSlot, TrophyPlace } from '../../lib/contracts';
import { DecorOnStage, type StageDecor } from './decor3d';
import { frameAt } from './textures';

export type BodyAnimation = 'idle' | 'walk' | 'run' | 'wave' | 'crouch' | 'hit' | 'fly';
export const BODY_ANIMATIONS: readonly BodyAnimation[] = [
  'idle',
  'walk',
  'run',
  'wave',
  'crouch',
  'hit',
  'fly',
];

export type ViewAngle = 'front' | 'threeQuarter' | 'back' | 'spin';
export const VIEW_ANGLES: readonly ViewAngle[] = ['front', 'threeQuarter', 'back', 'spin'];

const ANGLES: Record<Exclude<ViewAngle, 'spin'>, number> = {
  front: 0,
  threeQuarter: Math.PI / 5,
  back: Math.PI,
};

/** Where the camera aims and stands when focusing on a specific body zone. */
export interface StageFocus {
  target: [number, number, number];
  distance: number;
  /** Starting Y rotation of the character (radians); keeps the focused side facing the camera. */
  yaw?: number;
  /** Vertical camera elevation angle (radians; positive looks slightly downward). */
  pitch?: number;
}

/** Camera focus for a cosmetic's slot on the character. */
export function focusForSlot(slot: DecorSlot): StageFocus {
  switch (slot) {
    case 'head':
      return { target: [0, 15.5, 0], distance: 32, yaw: 0.35, pitch: 0.12 };
    case 'face':
      return { target: [0, 12, 0], distance: 22, yaw: 0.25, pitch: 0.05 };
    case 'neck':
      return { target: [0, 7.5, 0], distance: 24, yaw: 0.3, pitch: 0.06 };
    case 'shoulder':
      return { target: [0, 7, 0], distance: 26, yaw: 0.45, pitch: 0.1 };
    case 'chest':
      return { target: [0, 4.5, 0], distance: 26, yaw: 0.3, pitch: 0.05 };
    case 'back':
      return { target: [0, 4.5, 0], distance: 40, yaw: Math.PI - 0.45, pitch: 0.1 };
    case 'tail':
      return { target: [0, -3.5, 0], distance: 28, yaw: Math.PI - 0.55, pitch: 0.08 };
    case 'waist':
      return { target: [0, -2.5, 0], distance: 25, yaw: 0.4, pitch: 0.08 };
    case 'arm':
      return { target: [0, 1, 0], distance: 26, yaw: 0.65, pitch: 0.06 };
  }
}

/** Camera focus for a trophy's placement on the character. */
export function focusForTrophy(place: TrophyPlace): StageFocus {
  switch (place) {
    case 'head':
      return { target: [0, 13.5, 0], distance: 24, yaw: 0.35, pitch: 0.12 };
    case 'chest':
      return { target: [0, 4.5, 0], distance: 24, yaw: 0.3, pitch: 0.05 };
    case 'back':
      return { target: [0, 3.5, 0], distance: 30, yaw: Math.PI - 0.45, pitch: 0.1 };
    case 'hip_right':
      return { target: [0, -4.4, 0], distance: 18, yaw: 0.65, pitch: 0.08 };
    case 'hip_left':
      return { target: [0, -4.4, 0], distance: 18, yaw: -0.65, pitch: 0.08 };
  }
}

function sameFocus(a: StageFocus | null, b: StageFocus | null): boolean {
  if (a === b) return true;
  if (a === null || b === null) return false;
  return (
    a.target[0] === b.target[0] &&
    a.target[1] === b.target[1] &&
    a.target[2] === b.target[2] &&
    a.distance === b.distance &&
    a.yaw === b.yaw &&
    a.pitch === b.pitch
  );
}

/** A texture ready for the character: its frames and how long each shows. */
export interface Frames {
  /** Changes when the texture does, so frames are only swapped when needed. */
  key: string;
  frames: readonly HTMLCanvasElement[];
  durations: readonly number[];
}

export interface Scene {
  skin: Frames | null;
  slim: boolean;
  cape: Frames | null;
  back: 'cape' | 'elytra';
  animation: BodyAnimation;
  layer2: boolean;
  nameTag: string | null;
  /** A frame held still (paused in the frame editor); null follows the clock. */
  frame: number | null;
  /** False while paused (at first so with the setting "reduce motion"): nothing
   * moves by itself, and an animated texture holds the frame it was on. */
  moving: boolean;
  /** The 3D cosmetics worn or tried on; none when left out. */
  decor?: readonly StageDecor[];
}

type Library = typeof import('skinview3d');
type Three = typeof import('three');

let webgl: boolean | null = null;

/** Whether this webview can draw WebGL at all; asked before loading three.js. Asked
 * once: each probe is a context of its own, and the webview holds only a few. */
export function webglAvailable(): boolean {
  if (webgl !== null) return webgl;
  if (typeof WebGLRenderingContext === 'undefined') return (webgl = false);
  try {
    const canvas = document.createElement('canvas');
    const gl = canvas.getContext('webgl2') ?? canvas.getContext('webgl');
    gl?.getExtension('WEBGL_lose_context')?.loseContext();
    webgl = gl !== null;
  } catch {
    webgl = false;
  }
  return webgl;
}

/** Frees a name tag's picture and material (the viewer only takes it off the scene). */
function disposeNameTag(tag: unknown) {
  if (typeof tag !== 'object' || tag === null || !('material' in tag)) return;
  const material = (tag as { material: { map?: { dispose(): void } | null; dispose(): void } })
    .material;
  material.map?.dispose();
  material.dispose();
}

/** The crouch a little slower than the library's, still lively. */
const CROUCH_SPEED = 0.7;

function animationOf(lib: Library, id: BodyAnimation): PlayerAnimation {
  switch (id) {
    case 'walk':
      return new lib.WalkingAnimation();
    case 'run':
      return new lib.RunningAnimation();
    case 'wave':
      return new lib.WaveAnimation();
    case 'crouch': {
      // At the library's own pace the character bobs several times a second.
      const crouch = new lib.CrouchAnimation();
      crouch.speed = CROUCH_SPEED;
      return crouch;
    }
    case 'hit':
      return new lib.HitAnimation();
    case 'fly':
      return new lib.FlyingAnimation();
    case 'idle':
      return new lib.IdleAnimation();
  }
}

/** The neck's height over the middle of skinview3d's character. */
const NECK = 8;
/** How high an item may reach before the usual camera would cut it. */
const ROOM = 22;

/** Where the camera looks and half of what it must show, so that a crown floating over the
 * head is whole, with the feet over the stage's buttons as they always are. */
export function framingOf(top: number | null): { y: number; half: number } {
  const high = (top ?? 0) + NECK;
  if (high <= ROOM) return { y: 0, half: 0 };
  const seen = (high + 16) / 0.8;
  return { y: high + 0.03 * seen - seen / 2, half: seen / 2 };
}

/** One character on one canvas. */
export class Stage3D {
  private readonly lib: Library;
  private readonly viewer: SkinViewer;
  private readonly decor: DecorOnStage;
  private scene: Scene | null = null;
  private view: ViewAngle = 'spin';
  private zoom = 0.7;
  private focus: StageFocus | null = null;
  /** What a tall hat needs in sight (`framingOf`). */
  private framing = framingOf(null);
  private solo = false;
  private soloKey = '';
  private hovered = false;
  private shownSkin = '';
  private shownCape = '';
  /** The clock's time the frames stand still at; null while they move. */
  private stillAt: number | null = null;
  private readonly timer: ReturnType<typeof setInterval>;
  private readonly onVisibility = () => {
    this.viewer.renderPaused = document.hidden;
  };
  /** Keep pan targets within the figure's bounds so users never lose the character off-screen. */
  private readonly onControlsChange = () => {
    const t = this.viewer.controls.target;
    const c = this.viewer.camera.position;
    const limit = this.solo
      ? { x: 8, minY: -8, maxY: 8, z: 8 }
      : { x: 10, minY: -18, maxY: 22, z: 10 };
    const cx = Math.min(Math.max(t.x, -limit.x), limit.x);
    const cy = Math.min(Math.max(t.y, limit.minY), limit.maxY);
    const cz = Math.min(Math.max(t.z, -limit.z), limit.z);
    if (cx !== t.x || cy !== t.y || cz !== t.z) {
      c.x += cx - t.x;
      c.y += cy - t.y;
      c.z += cz - t.z;
      t.set(cx, cy, cz);
    }
  };

  private constructor(
    lib: Library,
    three: Three,
    canvas: HTMLCanvasElement,
    width: number,
    height: number,
  ) {
    this.lib = lib;
    this.viewer = new lib.SkinViewer({ canvas, width, height, zoom: this.zoom });
    this.decor = new DecorOnStage(three, this.viewer.playerObject);
    this.viewer.autoRotateSpeed = 0.6;
    const controls = this.viewer.controls;
    controls.enablePan = true;
    controls.screenSpacePanning = true;
    controls.minDistance = 6;
    controls.maxDistance = 140;
    controls.addEventListener('change', this.onControlsChange);
    this.timer = setInterval(() => {
      this.showFrames(false);
    }, 40);
    document.addEventListener('visibilitychange', this.onVisibility);
    this.onVisibility();
  }

  /** Loads three.js and makes the character; throws when WebGL does not start. */
  static async create(canvas: HTMLCanvasElement, width: number, height: number): Promise<Stage3D> {
    const [lib, three] = await Promise.all([import('skinview3d'), import('three')]);
    return new Stage3D(lib, three, canvas, width, height);
  }

  /** Shows a scene; only what changed is redone. */
  set(next: Scene) {
    const before = this.scene;
    this.scene = next;
    const v = this.viewer;
    if (!this.solo) {
      if (before?.animation !== next.animation) {
        v.animation = animationOf(this.lib, next.animation);
      }
      if (v.animation !== null) v.animation.paused = !next.moving;
    }
    if (next.moving) {
      this.stillAt = null;
    } else if (this.stillAt === null) {
      // Paused while moving: the frame shown now stays; still from the start: the first.
      this.stillAt = before?.moving === true ? Date.now() : 0;
    }
    if (before?.nameTag !== next.nameTag) {
      disposeNameTag(v.nameTag);
      v.nameTag =
        next.nameTag === null
          ? null
          : new this.lib.NameTagObject(next.nameTag, { font: '48px system-ui, sans-serif' });
    }
    const forceSkin = before?.slim !== next.slim || before.skin?.key !== next.skin?.key;
    const forceCape =
      before?.back !== next.back ||
      before.animation !== next.animation ||
      before.cape?.key !== next.cape?.key;
    if (before?.decor !== next.decor) {
      this.decor.set(next.decor ?? []);
      const framed = this.framing;
      this.framing = framingOf(this.decor.top());
      if (!this.solo && this.focus === null && framed.half !== this.framing.half)
        this.applyCamera(false);
    }
    this.showFrames(forceSkin, forceCape);
    if (this.solo) {
      this.applySoloBody(true);
      const decorKey = (next.decor ?? []).map((d) => d.key).join('|');
      if (decorKey !== this.soloKey) {
        this.soloKey = decorKey;
        this.frameSolo(true);
      }
    } else if (before?.layer2 !== next.layer2 || forceSkin) {
      v.playerObject.skin.setInnerLayerVisible(true);
      v.playerObject.skin.setOuterLayerVisible(next.layer2);
    }
    this.applyRotation();
  }

  setView(view: ViewAngle) {
    this.view = view;
    if (view !== 'spin') {
      this.viewer.playerWrapper.rotation.y = ANGLES[view];
      this.applyCamera(false);
    }
    this.applyRotation();
  }

  /** How near the camera is (skinview3d's zoom, 0.7 at first): less shows room around the
   * character for wings and tall hats. */
  setZoom(zoom: number) {
    this.zoom = zoom;
    if (!this.solo && this.focus === null) this.applyCamera(false);
  }

  /** Focuses the camera on a specific body zone (`null` returns to full-body framing). */
  setFocus(focus: StageFocus | null) {
    if (sameFocus(this.focus, focus)) return;
    this.focus = focus;
    if (!this.solo) this.applyCamera(true);
  }

  /** Hides the character body and centres the camera directly on the 3D cosmetic or trophy. */
  setSolo(solo: boolean) {
    if (solo === this.solo) return;
    this.solo = solo;
    if (solo) {
      this.applySoloBody(true);
      this.soloKey = (this.scene?.decor ?? []).map((d) => d.key).join('|');
      this.frameSolo(true);
    } else {
      this.soloKey = '';
      this.viewer.playerObject.position.set(0, 0, 0);
      this.applySoloBody(false);
      this.applyCamera(true);
    }
    this.applyRotation();
  }

  /** Multiplies the current camera distance from its target (< 1 zooms in, > 1 zooms out). */
  zoomBy(factor: number) {
    const c = this.viewer.controls;
    const offset = this.viewer.camera.position.clone().sub(c.target);
    const len = offset.length();
    if (len <= 0.001) return;
    const next = Math.min(Math.max(len * factor, c.minDistance), c.maxDistance);
    offset.multiplyScalar(next / len);
    this.viewer.camera.position.copy(c.target).add(offset);
    c.update();
  }

  /** The pointer only turns the character: the wheel and a pinch stay the page's. */
  turnOnly() {
    this.viewer.controls.enableZoom = false;
    this.viewer.controls.enablePan = false;
  }

  /** Turns the character by a step (the arrow keys); it stops spinning. */
  turn(radians: number) {
    this.view = 'front';
    this.viewer.playerWrapper.rotation.y += radians;
    this.applyRotation();
  }

  /** The camera as it was, the character facing it (a double click). */
  reset() {
    if (this.solo) {
      this.frameSolo(true);
    } else {
      this.applyCamera(true);
    }
  }

  /** The pointer over the character stops it spinning. */
  hover(over: boolean) {
    this.hovered = over;
    this.applyRotation();
  }

  setSize(width: number, height: number) {
    this.viewer.setSize(width, height);
  }

  /** A PNG of the character as it stands now, `size` pixels square, with a
   * transparent background. Drawn and read in one go, so the page never shows the
   * larger canvas. */
  snapshot(size: number): string {
    const v = this.viewer;
    const { width, height, pixelRatio } = v;
    v.pixelRatio = 1;
    v.setSize(size, size);
    v.render();
    const url = v.canvas.toDataURL('image/png');
    v.pixelRatio = pixelRatio;
    v.setSize(width, height);
    v.render();
    return url;
  }

  /** Whether the WebGL context was lost (a driver reset, sleep). */
  get lost(): boolean {
    return this.viewer.renderer.getContext().isContextLost();
  }

  dispose() {
    clearInterval(this.timer);
    document.removeEventListener('visibilitychange', this.onVisibility);
    this.viewer.controls.removeEventListener('change', this.onControlsChange);
    this.decor.dispose();
    disposeNameTag(this.viewer.nameTag);
    this.viewer.dispose();
  }

  private distanceForZoom(zoom: number): number {
    const fovRad = ((this.viewer.fov / 180) * Math.PI) / 2;
    return Math.min(Math.max(4.5 + 16.5 / Math.tan(fovRad) / zoom, 10), 140);
  }

  private applyCamera(resetYaw: boolean) {
    const v = this.viewer;
    const focus = this.focus;
    const target: [number, number, number] = focus?.target ?? [0, this.framing.y, 0];
    const distance =
      focus?.distance ??
      Math.max(
        this.distanceForZoom(this.zoom),
        this.framing.half / Math.tan(((v.fov / 180) * Math.PI) / 2),
      );
    const pitch = focus?.pitch ?? 0;
    v.controls.minDistance = focus === null ? 8 : 6;
    v.controls.target.set(target[0], target[1], target[2]);
    v.camera.position.set(
      target[0],
      target[1] + Math.sin(pitch) * distance,
      target[2] + Math.cos(pitch) * distance,
    );
    v.camera.lookAt(target[0], target[1], target[2]);
    if (resetYaw) {
      if (focus?.yaw !== undefined) {
        v.playerWrapper.rotation.y = focus.yaw;
      } else if (this.view !== 'spin') {
        v.playerWrapper.rotation.y = ANGLES[this.view];
      }
    }
    v.controls.update();
  }

  private applySoloBody(hide: boolean) {
    const v = this.viewer;
    if (hide) {
      v.animation = null;
      v.playerObject.resetJoints();
      v.playerObject.skin.setInnerLayerVisible(false);
      v.playerObject.skin.setOuterLayerVisible(false);
      v.playerObject.cape.visible = false;
      v.playerObject.elytra.visible = false;
      v.playerObject.ears.visible = false;
    } else {
      v.playerObject.skin.setInnerLayerVisible(true);
      v.playerObject.skin.setOuterLayerVisible(this.scene?.layer2 ?? true);
      if (this.scene !== null) {
        const back = this.scene.animation === 'fly' ? 'elytra' : this.scene.back;
        v.playerObject.cape.visible = this.scene.cape !== null && back === 'cape';
        v.playerObject.elytra.visible = this.scene.cape !== null && back === 'elytra';
        v.animation = animationOf(this.lib, this.scene.animation);
        v.animation.paused = !this.scene.moving;
      }
    }
  }

  private frameSolo(resetYaw: boolean) {
    const v = this.viewer;
    const bounds = this.decor.bounds();
    if (bounds !== null) {
      v.playerObject.position.set(-bounds.center[0], -bounds.center[1], -bounds.center[2]);
    } else {
      v.playerObject.position.set(0, 0, 0);
    }
    const fovHalf = ((v.fov / 180) * Math.PI) / 2;
    const distance =
      bounds === null ? 24 : Math.min(Math.max((bounds.radius / Math.sin(fovHalf)) * 1.4, 7), 85);
    const pitch = 0.14;
    v.controls.minDistance = bounds === null ? 4 : Math.max(bounds.radius * 0.8, 3.5);
    v.controls.target.set(0, 0, 0);
    v.camera.position.set(0, Math.sin(pitch) * distance, Math.cos(pitch) * distance);
    v.camera.lookAt(0, 0, 0);
    if (resetYaw) {
      v.playerWrapper.rotation.y = this.focus?.yaw ?? 0.35;
    }
    v.controls.update();
  }

  private applyRotation() {
    const moving = this.scene?.moving ?? true;
    this.viewer.autoRotate = this.view === 'spin' && moving && !this.hovered;
  }

  /** Puts the frame due now on the character, when it is not there already. */
  private showFrames(forceSkin: boolean, forceCape = forceSkin) {
    const scene = this.scene;
    if (scene === null) return;
    const now = Date.now();
    const pick = (texture: Frames) =>
      scene.frame !== null
        ? Math.min(Math.max(0, scene.frame), texture.frames.length - 1)
        : frameAt(texture.durations, this.stillAt ?? now);
    const v = this.viewer;
    if (scene.skin === null) {
      if (forceSkin || this.shownSkin !== '') v.loadSkin(null);
      this.shownSkin = '';
    } else {
      const index = pick(scene.skin);
      const key = `${scene.skin.key}:${String(index)}`;
      const frame = scene.skin.frames[index];
      if (frame !== undefined && (forceSkin || key !== this.shownSkin)) {
        v.loadSkin(frame, { model: scene.slim ? 'slim' : 'default' });
        if (this.solo) {
          v.playerObject.skin.setInnerLayerVisible(false);
          v.playerObject.skin.setOuterLayerVisible(false);
        } else {
          v.playerObject.skin.setOuterLayerVisible(scene.layer2);
        }
        this.shownSkin = key;
      }
    }
    // Flying is always on elytra, as in the game.
    const back = scene.animation === 'fly' ? 'elytra' : scene.back;
    if (scene.cape === null) {
      if (forceCape || this.shownCape !== '') v.loadCape(null);
      this.shownCape = '';
    } else {
      const index = pick(scene.cape);
      const key = `${scene.cape.key}:${String(index)}:${back}`;
      const frame = scene.cape.frames[index];
      if (frame !== undefined && (forceCape || key !== this.shownCape)) {
        v.loadCape(frame, { backEquipment: back });
        if (this.solo) {
          v.playerObject.cape.visible = false;
          v.playerObject.elytra.visible = false;
        }
        this.shownCape = key;
      }
    }
    this.decor.pose((this.stillAt ?? now) / 1000, pick);
  }
}

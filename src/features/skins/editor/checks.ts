// What the editor checks before a skin is saved, and the fix for holes: a pixel the
// base layer leaves transparent is black in the game.
import { type Layout } from './layout';
import { type Picture, type Step } from './picture';

export interface Checks {
  /** Base pixels with nothing in them: black in the game. */
  holes: number[];
  /** Base pixels partly see-through: the game shows them opaque. */
  seeThrough: number[];
  /** Nothing on the outer layer: a hint, not a fault. */
  emptyOuter: boolean;
}

export function check(picture: Picture, layout: Layout): Checks {
  const holes: number[] = [];
  const seeThrough: number[] = [];
  for (const index of layout.layerPixels('base')) {
    const a = picture.alpha(index);
    if (a === 0) holes.push(index);
    else if (a < 255) seeThrough.push(index);
  }
  const emptyOuter = layout.layerPixels('outer').every((index) => picture.alpha(index) === 0);
  return { holes, seeThrough, emptyOuter };
}

/** Whether the skin may be saved as it is: holes and see-through base pixels are
 * shown and fixed, or saved knowingly; only these two hold a save back. */
export function clean(checks: Checks): boolean {
  return checks.holes.length === 0 && checks.seeThrough.length === 0;
}

/** Paints every hole of the base layer with the nearest colour of its own face (or of
 * its part, when the face is empty), and makes see-through base pixels opaque. */
export function fixHoles(step: Step, picture: Picture, layout: Layout) {
  const size = layout.size;
  const found = check(picture, layout);
  for (const index of found.seeThrough) {
    step.set(index, (picture.word(index) | 0xff000000) >>> 0);
  }
  for (const index of found.holes) {
    const x = index % size;
    const y = Math.floor(index / size);
    const place = layout.at(x, y);
    if (place === null) continue;
    const f = place.face;
    let best = -1;
    let bestDistance = Infinity;
    const consider = (i: number) => {
      if (picture.alpha(i) !== 255) return;
      const d = Math.abs((i % size) - x) + Math.abs(Math.floor(i / size) - y);
      if (d < bestDistance) {
        bestDistance = d;
        best = i;
      }
    };
    for (let py = f.y; py < f.y + f.h; py++) {
      for (let px = f.x; px < f.x + f.w; px++) consider(py * size + px);
    }
    if (best < 0) for (const i of layout.pixelsOf(f.part, 'base')) consider(i);
    // A part with nothing at all in it gets a mid grey.
    step.set(index, best < 0 ? 0xff808080 : picture.word(best));
  }
}

// Changes of a whole skin: the old 64×32 layout to 64×64, a size up or down, and
// classic arms to slim ones and back. Each makes a new picture, its glow moved with it.
import { type FaceName, Layout, type PartName } from './layout';
import { Picture } from './picture';

/** The old layout (64×32, or its HD sizes) as the game reads it today: the top half
 * kept, the left arm and leg the right ones mirrored, no outer layer but the hat. */
export function fromLegacy(width: number, data: Uint8ClampedArray): Picture {
  if (
    !Number.isInteger(width) ||
    width < 64 ||
    width % 64 !== 0 ||
    data.length !== width * (width / 2) * 4
  ) {
    throw new RangeError('not a 64×32 skin');
  }
  const out = new Picture(width);
  out.data.set(data);
  const layout = new Layout(width, false);
  // The mirror of a right limb's pixel is its place on the left one.
  for (const from of ['rightArm', 'rightLeg'] as const) {
    for (const index of layout.pixelsOf(from, 'base')) {
      const other = layout.mirror(index % width, Math.floor(index / width));
      if (other === null) continue;
      out.setWord(other[1] * width + other[0], out.word(index));
    }
  }
  return out;
}

/** A skin at another size: up, each pixel becomes a square of them; down, each
 * square becomes its top left pixel (the screen warns before that). */
export function resized(picture: Picture, size: number): Picture {
  if (size === picture.size) return picture.clone();
  const out = new Picture(size);
  const scale = picture.size / size;
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const sx = Math.floor(x * scale);
      const sy = Math.floor(y * scale);
      const from = sy * picture.size + sx;
      out.setWord(y * size + x, picture.word(from));
      out.glow[y * size + x] = picture.level(from);
    }
  }
  return out;
}

const ARMS: readonly PartName[] = ['rightArm', 'leftArm'];
const WIDE: readonly FaceName[] = ['top', 'bottom', 'front', 'back'];

/** Which column of the old face each column of the new one takes, in 64-pixel
 * columns: 4 → 3 drops the second, 3 → 4 repeats it. */
function columnsFor(slim: boolean): number[] {
  return slim ? [0, 2, 3] : [0, 1, 1, 2];
}

/** The arms moved to the other width: faces as wide as the arm lose or repeat a
 * column, the sides keep theirs; what the old arms covered and the new ones do not
 * is cleared. */
export function withArms(picture: Picture, slim: boolean, wasSlim: boolean): Picture {
  if (slim === wasSlim) return picture.clone();
  const size = picture.size;
  const k = size / 64;
  const from = new Layout(size, wasSlim);
  const to = new Layout(size, slim);
  const out = picture.clone();
  for (const part of ARMS) {
    for (const layer of ['base', 'outer'] as const) {
      for (const index of from.pixelsOf(part, layer)) {
        out.setWord(index, 0);
        out.glow[index] = 0;
      }
    }
  }
  const columns = columnsFor(slim);
  for (const part of ARMS) {
    for (const layer of ['base', 'outer'] as const) {
      for (const name of ['top', 'bottom', 'right', 'front', 'left', 'back'] as const) {
        const a = from.face(part, layer, name);
        const b = to.face(part, layer, name);
        for (let y = 0; y < b.h; y++) {
          for (let x = 0; x < b.w; x++) {
            const sx = WIDE.includes(name) ? (columns[Math.floor(x / k)] ?? 0) * k + (x % k) : x;
            const source = (a.y + y) * size + a.x + sx;
            out.setWord((b.y + y) * size + b.x + x, picture.word(source));
            out.glow[(b.y + y) * size + b.x + x] = picture.level(source);
          }
        }
      }
    }
  }
  return out;
}

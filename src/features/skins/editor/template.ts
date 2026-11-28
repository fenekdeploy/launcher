// Our own starting figure for a new skin: plain clothes with light from above.
// The game's own skins belong to Mojang, so the editor never starts from them.
import { type Face, Layout } from './layout';
import { Picture, pack } from './picture';

type Rgb = readonly [number, number, number];

const SKIN: Rgb = [196, 160, 132];
const HAIR: Rgb = [92, 84, 80];
const SHIRT: Rgb = [120, 134, 156];
const PANTS: Rgb = [78, 86, 104];
const SHOES: Rgb = [58, 60, 66];
const WHITE: Rgb = [244, 244, 240];
const EYE: Rgb = [60, 64, 80];

/** Lighter on top, darker below and at the sides, as if lit from above. */
const SHADE: Record<Face['face'], number> = {
  top: 1.12,
  bottom: 0.78,
  right: 0.9,
  front: 1,
  left: 0.9,
  back: 0.94,
};

/** The colour of a pixel of the figure, in 64-pixel units within its face. */
function colorAt(f: Face, x: number, y: number): Rgb {
  switch (f.part) {
    case 'head':
      if (f.face === 'top' || f.face === 'back') return HAIR;
      if (f.face !== 'bottom' && y < 2) return HAIR;
      if (f.face === 'front' && y === 4) {
        if (x === 2 || x === 5) return EYE;
        if (x === 1 || x === 6) return WHITE;
      }
      return SKIN;
    case 'body':
      return SHIRT;
    case 'rightArm':
    case 'leftArm':
      return f.face === 'top' || (f.face !== 'bottom' && y < 4) ? SHIRT : SKIN;
    case 'rightLeg':
    case 'leftLeg':
      return f.face === 'bottom' || y >= 9 ? SHOES : PANTS;
  }
}

/** A new skin's picture: the figure on the base layer, nothing on the outer one. */
export function blankSkin(size: number, slim: boolean): Picture {
  const picture = new Picture(size);
  const layout = new Layout(size, slim);
  const k = size / 64;
  for (const f of layout.faces) {
    if (f.layer !== 'base') continue;
    const shade = SHADE[f.face];
    for (let y = 0; y < f.h; y++) {
      for (let x = 0; x < f.w; x++) {
        const [r, g, b] = colorAt(f, Math.floor(x / k), Math.floor(y / k));
        picture.setWord(
          (f.y + y) * size + f.x + x,
          pack({
            r: Math.min(255, Math.round(r * shade)),
            g: Math.min(255, Math.round(g * shade)),
            b: Math.min(255, Math.round(b * shade)),
            a: 255,
          }),
        );
      }
    }
  }
  return picture;
}

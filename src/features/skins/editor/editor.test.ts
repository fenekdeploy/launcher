import { describe, expect, it } from 'vitest';
import { check, clean, fixHoles } from './checks';
import { fromLegacy, resized, withArms } from './convert';
import { Layout } from './layout';
import { type PickMesh, hits, invert, rayOf, texel, transform } from './pick';
import { History, Picture, Step, distance, hexOf, pack, parseHex } from './picture';
import { blankSkin } from './template';
import { type Target, brush, fill, line, pick, replaceColor, skinColors } from './tools';

const RED = { r: 255, g: 0, b: 0, a: 255 };
const BLUE = { r: 0, g: 0, b: 255, a: 255 };
const ALL: Target = { layers: ['base', 'outer'], hidden: [] };
const BASE: Target = { layers: ['base'], hidden: [] };

describe('layout', () => {
  it('names the pixels of the 64×64 skin as the game lays them out', () => {
    const layout = new Layout(64, false);
    expect(layout.at(8, 8)).toMatchObject({
      face: { part: 'head', layer: 'base', face: 'front' },
      fx: 0,
      fy: 0,
    });
    expect(layout.at(40, 8)?.face).toMatchObject({ part: 'head', layer: 'outer', face: 'front' });
    expect(layout.at(20, 20)?.face).toMatchObject({ part: 'body', face: 'front' });
    expect(layout.at(44, 20)?.face).toMatchObject({ part: 'rightArm', face: 'front' });
    expect(layout.at(36, 52)?.face).toMatchObject({ part: 'leftArm', face: 'front' });
    expect(layout.at(20, 52)?.face).toMatchObject({ part: 'leftLeg', face: 'front' });
    expect(layout.at(4, 52)?.face).toMatchObject({
      part: 'leftLeg',
      layer: 'outer',
      face: 'front',
    });
    // The corners the game never reads.
    expect(layout.at(0, 0)).toBeNull();
    expect(layout.at(56, 16)).toBeNull();
    expect(layout.at(-1, 3)).toBeNull();
    expect(layout.at(64, 3)).toBeNull();
    expect(layout.at(1.5, 3)).toBeNull();
  });

  it('every face has its own pixels, none shared', () => {
    for (const slim of [false, true]) {
      const layout = new Layout(128, slim);
      const seen = new Set<number>();
      let total = 0;
      for (const layer of ['base', 'outer'] as const) {
        for (const index of layout.layerPixels(layer)) {
          seen.add(index);
          total++;
        }
      }
      expect(seen.size).toBe(total);
    }
  });

  it('slim arms leave the classic arm’s last column out', () => {
    const layout = new Layout(64, true);
    expect(layout.at(47, 20)?.face).toMatchObject({ part: 'rightArm', face: 'left' });
    expect(layout.at(54, 20)).toBeNull();
    expect(new Layout(64, false).at(54, 20)?.face).toMatchObject({
      part: 'rightArm',
      face: 'back',
    });
  });

  it('mirrors a limb on the other one and a face within itself', () => {
    const layout = new Layout(64, false);
    // Right arm front, first column ↔ left arm front, last column.
    expect(layout.mirror(44, 20)).toEqual([39, 52]);
    expect(layout.mirror(39, 52)).toEqual([44, 20]);
    // The head's right side (next to the front) ↔ its left side next to the front.
    expect(layout.mirror(7, 10)).toEqual([16, 10]);
    // The body's front mirrors within itself.
    expect(layout.mirror(20, 25)).toEqual([27, 25]);
    // Mirroring twice comes back, for every pixel and both sizes.
    for (const size of [64, 128]) {
      const big = new Layout(size, true);
      for (const index of big.layerPixels('base').concat(big.layerPixels('outer'))) {
        const x = index % size;
        const y = Math.floor(index / size);
        const m = big.mirror(x, y);
        expect(m).not.toBeNull();
        if (m !== null) expect(big.mirror(m[0], m[1])).toEqual([x, y]);
      }
    }
  });

  it('refuses sizes the game does not take', () => {
    expect(() => new Layout(32, false)).toThrow();
    expect(() => new Layout(100, false)).toThrow();
    expect(() => new Layout(Number.NaN, false)).toThrow();
  });
});

describe('picture and history', () => {
  it('reads and writes colours as typed', () => {
    expect(parseHex('#ff0000')).toEqual(RED);
    expect(parseHex('00FF0080')).toEqual({ r: 0, g: 255, b: 0, a: 128 });
    for (const junk of ['', '#fff', 'red', '#ff00001', '#gg0000', "#ff0000'; drop", '#ff0000\n']) {
      expect(parseHex(junk.replace('\n', 'x'))).toBeNull();
    }
    expect(hexOf(RED)).toBe('#ff0000');
    expect(hexOf({ r: 1, g: 2, b: 3, a: 4 })).toBe('#01020304');
    expect(distance(pack(RED), pack({ ...RED, r: 250 }))).toBe(5);
  });

  it('refuses pixels that do not match', () => {
    expect(() => new Picture(0)).toThrow();
    expect(() => new Picture(2000)).toThrow();
    expect(() => new Picture(64, new Uint8ClampedArray(10))).toThrow();
  });

  it('undoes and redoes whole steps, up to its limit', () => {
    const picture = new Picture(64);
    const history = new History(2);
    for (const color of [RED, BLUE, RED]) {
      const step = new Step(picture);
      step.set(0, pack(color));
      step.set(1, pack(color));
      history.push(step.done());
    }
    expect(history.undo(picture)).toBe(true);
    expect(picture.get(0)).toEqual(BLUE);
    expect(history.undo(picture)).toBe(true);
    expect(picture.get(0)).toEqual(RED);
    // The first step fell out of the two kept.
    expect(history.undo(picture)).toBe(false);
    expect(history.redo(picture)).toBe(true);
    expect(picture.get(1)).toEqual(BLUE);
    // A new step forgets what was undone.
    const step = new Step(picture);
    step.set(5, pack(RED));
    history.push(step.done());
    expect(history.canRedo).toBe(false);
  });

  it('a step that changes nothing is not kept', () => {
    const picture = new Picture(64);
    const step = new Step(picture);
    step.set(3, pack(RED));
    step.set(3, 0);
    expect(step.done()).toBeNull();
  });
});

describe('tools', () => {
  it('paints only faces, only the chosen layers, never a hidden part', () => {
    const picture = new Picture(64);
    const layout = new Layout(64, false);
    const step = new Step(picture);
    brush(step, layout, BASE, 0, 0, 1, RED, false);
    brush(step, layout, BASE, 40, 8, 1, RED, false);
    brush(step, layout, { layers: ['base'], hidden: ['head'] }, 8, 8, 1, RED, false);
    brush(step, layout, BASE, 20, 20, 1, RED, false);
    expect(picture.alpha(0)).toBe(0);
    expect(picture.alpha(8 * 64 + 40)).toBe(0);
    expect(picture.alpha(8 * 64 + 8)).toBe(0);
    expect(picture.get(20 * 64 + 20)).toEqual(RED);
  });

  it('the base layer takes a colour opaque, the outer one as it is', () => {
    const picture = new Picture(64);
    const layout = new Layout(64, false);
    const step = new Step(picture);
    const glass = { r: 10, g: 20, b: 30, a: 100 };
    brush(step, layout, ALL, 8, 8, 1, glass, false);
    brush(step, layout, ALL, 40, 8, 1, glass, false);
    expect(picture.alpha(8 * 64 + 8)).toBe(255);
    expect(picture.alpha(8 * 64 + 40)).toBe(100);
  });

  it('paints the mirror pixel too, and a brush of 1–4 pixels', () => {
    const picture = new Picture(64);
    const layout = new Layout(64, false);
    const step = new Step(picture);
    brush(step, layout, BASE, 44, 20, 1, RED, true);
    expect(picture.get(52 * 64 + 39)).toEqual(RED);
    const big = new Step(picture);
    brush(big, layout, BASE, 20, 22, 4, BLUE, false);
    expect(big.done()?.index.length).toBe(16);
    const huge = new Step(picture);
    brush(huge, layout, BASE, 20, 22, 99, RED, false);
    expect(huge.done()?.index.length).toBe(16);
  });

  it('a line between two points leaves no gaps', () => {
    const points = line(0, 0, 5, 2);
    expect(points[0]).toEqual([0, 0]);
    expect(points[points.length - 1]).toEqual([5, 2]);
    expect(points).toHaveLength(6);
    expect(line(3, 3, 3, 3)).toEqual([[3, 3]]);
  });

  it('fills a face, a part or the whole colour, within the tolerance', () => {
    const layout = new Layout(64, false);
    const make = () => {
      const p = blankSkin(64, false);
      return p;
    };
    const face = make();
    const s1 = new Step(face);
    fill(s1, face, layout, BASE, 20, 25, RED, 'face', 0, false);
    const f1 = s1.done();
    // The body's front is 8 × 12, all one shirt colour.
    expect(f1?.index.length).toBe(96);
    const part = make();
    const s2 = new Step(part);
    fill(s2, part, layout, BASE, 20, 25, RED, 'part', 40, false);
    expect(s2.done()?.index.length).toBe(layout.pixelsOf('body', 'base').length);
    const all = make();
    const s3 = new Step(all);
    fill(s3, all, layout, BASE, 20, 25, RED, 'all', 0, false);
    // The sleeves are shirt too.
    expect(all.get(16 * 64 + 44)).not.toEqual(RED);
    expect(all.get(20 * 64 + 44)).toEqual(RED);
  });

  it('the eyedropper, the colours of a skin and recolouring', () => {
    const picture = blankSkin(64, false);
    const layout = new Layout(64, false);
    const shirt = pick(picture, 20, 25);
    expect(shirt).not.toBeNull();
    expect(pick(picture, 64, 0)).toBeNull();
    expect(pick(picture, -1, 0)).toBeNull();
    const colors = skinColors(picture, layout, 5);
    expect(colors.length).toBeLessThanOrEqual(5);
    expect(colors.every((c) => c.a === 255)).toBe(true);
    if (shirt === null) return;
    const step = new Step(picture);
    replaceColor(step, picture, layout, shirt, BLUE);
    expect(picture.get(25 * 64 + 20)).toEqual(BLUE);
  });
});

describe('checks', () => {
  it('finds holes and see-through pixels in the base, and fixes them', () => {
    const layout = new Layout(64, false);
    const picture = blankSkin(64, false);
    expect(clean(check(picture, layout))).toBe(true);
    expect(check(picture, layout).emptyOuter).toBe(true);
    picture.setWord(25 * 64 + 20, 0);
    picture.setWord(26 * 64 + 20, pack({ ...RED, a: 100 }));
    const found = check(picture, layout);
    expect(found.holes).toEqual([25 * 64 + 20]);
    expect(found.seeThrough).toEqual([26 * 64 + 20]);
    const step = new Step(picture);
    fixHoles(step, picture, layout);
    expect(clean(check(picture, layout))).toBe(true);
    // An empty skin gets a grey, never nothing.
    const empty = new Picture(64);
    fixHoles(new Step(empty), empty, layout);
    expect(clean(check(empty, layout))).toBe(true);
  });
});

describe('convert', () => {
  it('opens the old 64×32 layout with mirrored left limbs', () => {
    const old = new Uint8ClampedArray(64 * 32 * 4);
    // A red pixel on the right arm's front, first column.
    old.set([255, 0, 0, 255], (20 * 64 + 44) * 4);
    const picture = fromLegacy(64, old);
    expect(picture.size).toBe(64);
    expect(picture.get(20 * 64 + 44)).toEqual(RED);
    expect(picture.get(52 * 64 + 39)).toEqual(RED);
    expect(() => fromLegacy(64, new Uint8ClampedArray(12))).toThrow();
  });

  it('doubles a skin without losing a pixel and halves it back', () => {
    const picture = blankSkin(64, false);
    const big = resized(picture, 128);
    expect(big.size).toBe(128);
    expect(big.get(50 * 128 + 41)).toEqual(picture.get(25 * 64 + 20));
    expect(resized(big, 64).data).toEqual(picture.data);
  });

  it('moves the arms to slim and back', () => {
    const picture = blankSkin(64, false);
    const slim = withArms(picture, true, false);
    // What only a classic arm covers is cleared.
    expect(slim.alpha(20 * 64 + 54)).toBe(0);
    expect(clean(check(slim, new Layout(64, true)))).toBe(true);
    const back = withArms(slim, false, true);
    expect(clean(check(back, new Layout(64, false)))).toBe(true);
    expect(withArms(picture, false, false).data).toEqual(picture.data);
  });

  it('the starting figure has no holes at either size and arm width', () => {
    for (const size of [64, 128]) {
      for (const slim of [false, true]) {
        expect(clean(check(blankSkin(size, slim), new Layout(size, slim)))).toBe(true);
      }
    }
  });
});

describe('painting on the figure', () => {
  // A head's front as skinview3d builds it: the square z = 4, 8 wide, facing +z,
  // its texture the head's front (8..16 × 8..16 of 64).
  const front: PickMesh = {
    part: 'head',
    layer: 'base',
    world: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
    positions: [-4, 4, 4, 4, 4, 4, -4, -4, 4, 4, -4, 4],
    uvs: [8 / 64, 1 - 8 / 64, 16 / 64, 1 - 8 / 64, 8 / 64, 1 - 16 / 64, 16 / 64, 1 - 16 / 64],
    index: [0, 2, 1, 2, 3, 1],
    doubleSided: false,
  };

  it('finds the texture pixel under the pointer', () => {
    const ray: [[number, number, number], [number, number, number]] = [
      [-3.5, 3.5, 20],
      [-3.5, 3.5, -20],
    ];
    const [hit] = hits([front], ray);
    expect(hit).toBeDefined();
    if (hit === undefined) return;
    expect(texel(hit, 64)).toEqual([8, 8]);
    expect(texel(hit, 128)).toEqual([17, 17]);
    const [low] = hits(
      [front],
      [
        [3.9, -3.9, 20],
        [3.9, -3.9, -20],
      ],
    );
    if (low !== undefined) expect(texel(low, 64)).toEqual([15, 15]);
  });

  it('a one-sided face is not hit from behind, a two-sided one is', () => {
    const behind: [[number, number, number], [number, number, number]] = [
      [0, 0, -20],
      [0, 0, 20],
    ];
    expect(hits([front], behind)).toHaveLength(0);
    expect(hits([{ ...front, doubleSided: true }], behind)).toHaveLength(1);
    // A ray beside the face misses it.
    expect(
      hits(
        [front],
        [
          [9, 0, 20],
          [9, 0, -20],
        ],
      ),
    ).toHaveLength(0);
  });

  it('the nearest box comes first, through its matrix', () => {
    const nearer: PickMesh = {
      ...front,
      layer: 'outer',
      doubleSided: true,
      // Moved 2 towards the viewer.
      world: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 2, 1],
    };
    const found = hits(
      [front, nearer],
      [
        [0, 0, 20],
        [0, 0, -20],
      ],
    );
    expect(found.map((h) => h.layer)).toEqual(['outer', 'base']);
  });

  it('matrices invert and points go through them', () => {
    const m = [2, 0, 0, 0, 0, 3, 0, 0, 0, 0, 4, 0, 5, 6, 7, 1];
    const inverse = invert(m);
    expect(inverse).not.toBeNull();
    if (inverse === null) return;
    const p = transform(inverse, transform(m, [1, 2, 3]));
    p.forEach((n, i) => {
      expect(n).toBeCloseTo([1, 2, 3][i] ?? 0);
    });
    expect(invert(new Array<number>(16).fill(0))).toBeNull();
    const identity = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
    expect(rayOf(identity, identity, 0.5, -0.5)).toEqual([
      [0.5, -0.5, -1],
      [0.5, -0.5, 1],
    ]);
  });
});

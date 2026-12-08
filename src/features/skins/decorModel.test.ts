import { describe, expect, it } from 'vitest';
import { decorFaces, parseDecorModel } from './decorModel';

/** One 2×4×1 box on the head, its pivot at its middle, every face on the texture. */
function model(overrides: Record<string, unknown> = {}) {
  const uv = [0, 0, 2, 4];
  return {
    v: 1,
    tex: [16, 16],
    bones: [{ attach: 'head', parent: null, pivot: [0, 8, 0], rot: [0, 0, 0] }],
    boxes: [
      {
        bone: 0,
        pivot: [0, 0, 0],
        rot: [0, 0, 0],
        from: [-1, 0, 0],
        to: [1, 4, 1],
        uv: [uv, uv, uv, uv, uv, null],
      },
    ],
    ...overrides,
  };
}

describe('a cosmetic model', () => {
  it('takes the JSON the mod takes and refuses what breaks its rules', () => {
    expect(parseDecorModel(model())).not.toBeNull();
    for (const bad of [
      null,
      7,
      model({ v: 2 }),
      model({ tex: [16, 32] }),
      model({ bones: [] }),
      model({ bones: [{ attach: 'tail', parent: null, pivot: [0, 0, 0], rot: [0, 0, 0] }] }),
      model({ bones: [{ attach: 'head', parent: 0, pivot: [0, 0, 0], rot: [0, 0, 0] }] }),
      model({ bones: [{ attach: 'head', parent: null, pivot: [0, 99, 0], rot: [0, 0, 0] }] }),
      model({ boxes: Array.from({ length: 65 }, () => model().boxes[0]) }),
      model({
        boxes: [{ ...model().boxes[0], uv: [[0, 0, 17, 4], null, null, null, null, null] }],
      }),
      model({ anim: { length: 0, tracks: [] } }),
      model({
        anim: {
          length: 1,
          tracks: [
            {
              bone: 0,
              ch: 'rot',
              keys: [
                [0.5, 0, 0, 0, 0],
                [0.2, 0, 0, 0, 0],
              ],
            },
          ],
        },
      }),
    ]) {
      expect(parseDecorModel(bad)).toBeNull();
    }
  });

  it('gives every face with a texture square, on the box, from its bone', () => {
    const parsed = parseDecorModel(model());
    if (parsed === null) throw new Error('parsed');
    const faces = decorFaces(parsed, 0);
    expect(faces).toHaveLength(5);
    for (const face of faces) {
      expect(face.part).toBe('head');
      const xs = [0, 3, 6, 9].map((i) => face.xyz[i]);
      const ys = [1, 4, 7, 10].map((i) => face.xyz[i]);
      for (const x of xs) expect(Math.abs(x ?? 9)).toBeCloseTo(1);
      for (const y of ys) expect([8, 12]).toContain(Math.round(y ?? 0));
      for (const u of face.uv) expect(u).toBeGreaterThanOrEqual(0);
    }
    // East: +x, outward.
    expect(faces[0]?.normal).toEqual([1, 0, 0]);
  });

  it('moves a bone by its animation, looping', () => {
    const turned = parseDecorModel(
      model({
        anim: {
          length: 2,
          tracks: [
            {
              bone: 0,
              ch: 'pos',
              keys: [
                [0, 0, 0, 0, 0],
                [1, 0, 2, 0, 0],
                [2, 0, 0, 0, 0],
              ],
            },
          ],
        },
      }),
    );
    if (turned === null) throw new Error('parsed');
    const lowest = (s: number) =>
      Math.min(...decorFaces(turned, s).flatMap((f) => [1, 4, 7, 10].map((i) => f.xyz[i] ?? 0)));
    expect(lowest(0)).toBeCloseTo(8);
    expect(lowest(0.5)).toBeCloseTo(9);
    expect(lowest(1)).toBeCloseTo(10);
    expect(lowest(3)).toBeCloseTo(10);
  });
});

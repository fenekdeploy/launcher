import { describe, expect, it } from 'vitest';
import { framingOf } from './stage3d';

describe('framingOf', () => {
  it('leaves the usual camera for what fits', () => {
    for (const top of [null, -4, 8, 14]) expect(framingOf(top)).toEqual({ y: 0, half: 0 });
  });

  it('shows a tall crown whole and the feet over the buttons', () => {
    const { y, half } = framingOf(19);
    expect(y + half).toBeGreaterThan(27);
    // The feet stay at the same share of the stage.
    expect((y + half + 16) / (2 * half)).toBeCloseTo(0.83, 2);
  });
});

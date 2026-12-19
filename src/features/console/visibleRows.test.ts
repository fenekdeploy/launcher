import { describe, expect, it } from 'vitest';
import {
  FIRST_ESTIMATE_PX,
  OVERSCAN_PX,
  UNKNOWN_VIEW_PX,
  estimate,
  visibleRange,
} from './visibleRows';

const keys = Array.from({ length: 10_000 }, (_, i) => i);

describe('visibleRange', () => {
  it('draws the view and a margin, and stands the rest in with their height', () => {
    const range = visibleRange(keys, new Map(), 100_000, 600);
    const drawn = range.end - range.start;
    expect(drawn).toBeLessThan((600 + 2 * OVERSCAN_PX) / FIRST_ESTIMATE_PX + 2);
    expect(range.before).toBe(range.start * FIRST_ESTIMATE_PX);
    expect(range.before + drawn * FIRST_ESTIMATE_PX + range.after).toBe(
      keys.length * FIRST_ESTIMATE_PX,
    );
    expect(range.before).toBeLessThanOrEqual(100_000 - OVERSCAN_PX);
  });

  it('uses measured heights and guesses the rest from their mean', () => {
    const heights = new Map([
      [0, 60],
      [1, 20],
    ]);
    expect(estimate(heights)).toBe(40);
    const range = visibleRange(keys.slice(0, 100), heights, 0, 100);
    expect(range.start).toBe(0);
    expect(range.after).toBe((100 - range.end) * 40);
  });

  it('draws something before the view was laid out and after the list got shorter', () => {
    const unknown = visibleRange(keys, new Map(), 0, 0);
    expect(unknown.start).toBe(0);
    expect(unknown.end).toBe((UNKNOWN_VIEW_PX + OVERSCAN_PX) / FIRST_ESTIMATE_PX);
    const past = visibleRange(keys.slice(0, 10), new Map(), 1_000_000, 600);
    expect(past.end).toBe(10);
    expect(past.start).toBe(0);
    expect(visibleRange([], new Map(), 50, 600)).toEqual({ start: 0, end: 0, before: 0, after: 0 });
  });

  it('takes junk scroll positions without drawing nothing or everything', () => {
    for (const top of [-500, Number.NaN, Number.POSITIVE_INFINITY]) {
      const range = visibleRange(keys, new Map(), top, 600);
      expect(range.end - range.start).toBeLessThan(200);
    }
  });
});

import { describe, expect, it } from 'vitest';
import { mixed, offered } from './places';

const places = ['a', 'a', 'b', 'c', 'c', 'd', 'e'].map((land, i) => ({ id: String(i), land }));

describe('the places offered', () => {
  it('keeps every place and puts different lands together', () => {
    for (let n = 0; n < 50; n += 1) {
      const order = mixed(places);
      expect(new Set(order.map((p) => p.id)).size).toBe(places.length);
      expect(new Set(order.slice(0, 3).map((p) => p.land)).size).toBe(3);
    }
  });

  it('still offers places when all are of one land', () => {
    expect(mixed(places.slice(0, 2))).toHaveLength(2);
  });

  it('goes round without leaving a place out', () => {
    expect(offered([1, 2, 3, 4, 5], 3)).toEqual([4, 5, 1]);
    expect(offered([1, 2], 0)).toEqual([1, 2]);
    expect(offered([], 0)).toEqual([]);
  });
});

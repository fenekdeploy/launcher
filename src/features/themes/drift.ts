/**
 * The pixel snow drifts of winter, as plain functions with no interface code, so
 * every place that shows the snow draws the same drifts.
 */

/** 0–99 from a number, the same every time. */
export function noise(i: number): number {
  const x = Math.sin(i * 12.9898 + 78.233) * 43758.5453;
  return Math.floor((x - Math.floor(x)) * 100);
}

/** Column heights of a drift in 4 px blocks, 4 to 16 px: each column a block higher
 * or lower than the last at most, the ends low. */
export function drift(columns: number, seed: number): number[] {
  const heights: number[] = [];
  let h = 8;
  for (let i = 0; i < columns; i += 1) {
    const n = noise(i + seed);
    h = Math.max(4, Math.min(16, h + (n < 30 ? -4 : n < 70 ? 0 : 4)));
    heights.push(i === 0 || i === columns - 1 ? 4 : h);
  }
  return heights;
}

/** The drift's outline over its columns, in a box `columns × 4` wide and 16 high. */
export function skyline(heights: readonly number[]): { fill: string; edge: string } {
  let edge = '';
  heights.forEach((h, i) => {
    const x = i * 4;
    edge += `${i === 0 ? 'M' : 'L'}${String(x)} ${String(16 - h)}H${String(x + 4)}`;
  });
  const end = heights.length * 4;
  return { fill: `M0 16${edge.replace(/^M/, 'L')}L${String(end)} 16Z`, edge };
}

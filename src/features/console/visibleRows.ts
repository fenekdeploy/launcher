/**
 * Which of the console's shown lines are drawn: those in view and a margin around them.
 * The console keeps up to 10,000 lines; drawing every one made 40,000 elements, slow to
 * lay out and scroll on a phone. The rest stand in as two empty blocks of their height.
 */

/** How far past the visible part lines are still drawn, in pixels, on each side. */
export const OVERSCAN_PX = 600;
/** A line's height before it was ever drawn, when no line has been measured yet. */
export const FIRST_ESTIMATE_PX = 20;
/** The view's height before the window laid it out (a test, the first paint). */
export const UNKNOWN_VIEW_PX = 800;

export interface Range {
  /** The first drawn line's index. */
  start: number;
  /** One past the last drawn line's index. */
  end: number;
  /** The height of the lines above the drawn ones. */
  before: number;
  /** The height of the lines below the drawn ones. */
  after: number;
}

/** The mean of the measured heights, or the first estimate when there are none. */
export function estimate(heights: ReadonlyMap<number, number>): number {
  if (heights.size === 0) return FIRST_ESTIMATE_PX;
  let sum = 0;
  for (const h of heights.values()) sum += h;
  return sum / heights.size;
}

/**
 * The lines to draw for a view scrolled `top` pixels down and `view` pixels high.
 * `keys` are the shown lines in order; `heights` holds those already measured.
 */
export function visibleRange(
  keys: readonly number[],
  heights: ReadonlyMap<number, number>,
  top: number,
  view: number,
): Range {
  const guess = estimate(heights);
  const height = view > 0 ? view : UNKNOWN_VIEW_PX;
  const from = Math.max(0, top - OVERSCAN_PX);
  const to = Math.max(0, top) + height + OVERSCAN_PX;
  let offset = 0;
  let start = keys.length;
  let before = 0;
  let end = keys.length;
  for (let i = 0; i < keys.length; i += 1) {
    const h = heights.get(keys[i] as number) ?? guess;
    if (start === keys.length && offset + h > from) {
      start = i;
      before = offset;
    }
    if (offset >= to) {
      end = i;
      break;
    }
    offset += h;
  }
  if (start === keys.length) {
    // Scrolled past the end (the list just got shorter): draw the last lines.
    start = Math.max(0, keys.length - Math.ceil(height / guess));
    end = keys.length;
    before = 0;
    for (let i = 0; i < start; i += 1) before += heights.get(keys[i] as number) ?? guess;
  }
  let after = 0;
  for (let i = end; i < keys.length; i += 1) after += heights.get(keys[i] as number) ?? guess;
  return { start, end, before, after };
}

/** How far one step of a memory scale goes, in MiB. */
export const HEAP_STEP = 256;

/**
 * A memory scale's end on its steps from `min`: the limit itself, or the first step past
 * it. A range input never stops between its steps, so the last step stands for the limit.
 */
export function scaleEnd(min: number, max: number): number {
  return min + Math.ceil((max - min) / HEAP_STEP) * HEAP_STEP;
}

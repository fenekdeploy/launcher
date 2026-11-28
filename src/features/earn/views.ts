import type { EarnCabinet } from '../../lib/contracts';

/** Views of the videos still counting, for the cabinet's totals. */
export function countingViews(cabinet: EarnCabinet): number {
  return cabinet.videos
    .filter((v) => v.state === 'counting' || v.state === 'review')
    .reduce((sum, v) => sum + v.views, 0);
}

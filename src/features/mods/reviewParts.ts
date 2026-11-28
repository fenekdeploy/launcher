import type { ModsReviewSection } from '../../lib/contracts';

export type Shot = ModsReviewSection['pictures'][number];

/** A section's text in parts, each ending at a claim that has pictures (or at the last
 * claim): the pictures go right after the claim they show, as on the site. */
export function reviewParts(
  claims: number,
  pictures: Shot[],
): { from: number; to: number; pictures: Shot[] }[] {
  const parts: { from: number; to: number; pictures: Shot[] }[] = [];
  let from = 0;
  for (let k = 0; k < claims; k++) {
    const here = pictures.filter((p) => p.after === k);
    if (here.length > 0 || k === claims - 1) {
      parts.push({ from, to: k + 1, pictures: here });
      from = k + 1;
    }
  }
  return parts;
}

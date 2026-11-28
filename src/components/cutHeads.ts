/** Heads cut from skins: drawn once per skin this run, then at once. */

/** Heads cut from skins this run, by the skin's data: URL; null for a skin with no head
 * in it. Kept so a screen shown again draws its heads at once. */
const cut = new Map<string, string | null>();
export const cutHeads: ReadonlyMap<string, string | null> = cut;
/** Skins whose heads are kept at most; the oldest go first. */
const CUT_KEPT = 24;
/** The sharpest head kept: a 512-wide HD skin's 64×64 face. */
const CUT_SIDE_MAX = 64;

/** Forgets the heads cut this run (tests start afresh). */
export function forgetCutHeads() {
  cut.clear();
}

/** Keeps a head cut from `texture`, the oldest going past the limit. */
export function keepCutHead(texture: string, head: string | null) {
  cut.delete(texture);
  cut.set(texture, head);
  for (const oldest of cut.keys()) {
    if (cut.size <= CUT_KEPT) break;
    cut.delete(oldest);
  }
}

/**
 * Cuts the face and the hat layer over it from a skin, at the skin's own resolution (8
 * pixels for a 64-wide skin, 16 for an HD ×2 one, up to 64), as a PNG data: URL; null
 * when the picture has no head in it.
 */
export function cutHead(texture: string): Promise<string | null> {
  return new Promise((resolve) => {
    const image = new Image();
    image.onload = () => {
      // A 64 px wide skin is 8 units of 8 px; the face and the hat lie in its first
      // 16 px rows, so old 64×32 skins, HD skins and strips of frames all have them.
      const unit = image.naturalWidth / 8;
      if (!Number.isFinite(unit) || unit <= 0 || image.naturalHeight < unit * 2) {
        resolve(null);
        return;
      }
      const side = Math.max(8, Math.min(CUT_SIDE_MAX, Math.round(unit)));
      const canvas = document.createElement('canvas');
      canvas.width = side;
      canvas.height = side;
      const context = canvas.getContext('2d');
      if (context === null) {
        resolve(null);
        return;
      }
      context.imageSmoothingEnabled = false;
      context.drawImage(image, unit, unit, unit, unit, 0, 0, side, side);
      context.drawImage(image, unit * 5, unit, unit, unit, 0, 0, side, side);
      const url = canvas.toDataURL('image/png');
      resolve(url.startsWith('data:image/png;base64,') ? url : null);
    };
    image.onerror = () => {
      resolve(null);
    };
    image.src = texture;
  });
}

/** Textures decoded this run, newest last: a screen shown again draws them at once. */
const decoded = new Map<string, HTMLImageElement>();
/** Pictures kept at most; the one drawn longest ago goes first. */
const KEPT = 24;

/** The picture for `src`, when it was decoded this run. */
export function decodedImage(src: string): HTMLImageElement | undefined {
  const image = decoded.get(src);
  return image !== undefined && image.complete && image.naturalWidth > 0 ? image : undefined;
}

/** Keeps a decoded picture for the next drawing of `src`. */
export function keepDecoded(src: string, image: HTMLImageElement) {
  decoded.delete(src);
  decoded.set(src, image);
  if (decoded.size > KEPT) {
    const oldest = decoded.keys().next().value;
    if (oldest !== undefined) decoded.delete(oldest);
  }
}

/** Forgets the pictures decoded this run (tests start afresh). */
export function forgetDecoded() {
  decoded.clear();
}

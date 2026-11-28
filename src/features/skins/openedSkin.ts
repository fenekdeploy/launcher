// A skin another app opened in the launcher on a phone, on its way from the
// opened file's sheet to the wardrobe, checked and kept by the core as a picked one. Kept once.
import type { PickedTexture } from '../../lib/contracts';

let waiting: PickedTexture | null = null;
const listeners = new Set<() => void>();

/** Hands the wardrobe a skin to try on. */
export function giveOpenedSkin(file: PickedTexture) {
  waiting = file;
  for (const listener of listeners) listener();
}

/** The skin waiting for the wardrobe, once. */
export function takeOpenedSkin(): PickedTexture | null {
  const file = waiting;
  waiting = null;
  return file;
}

/** Tells when a skin comes while the wardrobe is open. */
export function onOpenedSkin(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

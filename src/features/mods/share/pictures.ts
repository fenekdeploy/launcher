// The pictures a player may add to what they share.

/** The largest picture of the player's own (the catalog's limit). */
export const MAX_PICTURE = 512 * 1024;
export const PICTURE_TYPES: Record<string, string> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  webp: 'image/webp',
};

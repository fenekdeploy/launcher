/** The largest picture file the player may choose for an installation. */
export const PICTURE_FILE_BYTES = 5 * 1024 * 1024;
/** The side of the square kept for a chosen picture. */
export const PICTURE_SIDE = 128;

/** A `data:image/png;base64,` URL's bytes, for a world's picture. */
export function dataUrlBlob(url: string): Blob | null {
  const prefix = 'data:image/png;base64,';
  if (!url.startsWith(prefix)) return null;
  try {
    const text = atob(url.slice(prefix.length));
    const bytes = new Uint8Array(text.length);
    for (let i = 0; i < text.length; i += 1) bytes[i] = text.charCodeAt(i);
    return new Blob([bytes], { type: 'image/png' });
  } catch {
    return null;
  }
}

/**
 * A picture cut to its middle square and drawn at `size` × `size` (128 by default; a
 * world's icon is 64), as PNG base64. Small pictures such as a world's 64 × 64 icon are
 * enlarged without smoothing, so their pixels stay sharp. Null when the browser cannot
 * open the picture.
 */
export async function squarePng(file: Blob, size = PICTURE_SIDE): Promise<string | null> {
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file);
  } catch {
    return null;
  }
  try {
    const side = Math.min(bitmap.width, bitmap.height);
    if (side === 0) return null;
    const canvas = document.createElement('canvas');
    canvas.width = size;
    canvas.height = size;
    const context = canvas.getContext('2d');
    if (context === null) return null;
    context.imageSmoothingEnabled = side > size;
    context.drawImage(
      bitmap,
      (bitmap.width - side) / 2,
      (bitmap.height - side) / 2,
      side,
      side,
      0,
      0,
      size,
      size,
    );
    const url = canvas.toDataURL('image/png');
    const comma = url.indexOf(',');
    return url.startsWith('data:image/png;base64,') && comma > 0 ? url.slice(comma + 1) : null;
  } finally {
    bitmap.close();
  }
}

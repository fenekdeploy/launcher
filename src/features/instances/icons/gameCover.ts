import { artOf, artRuns, lookOf, type IconSource } from './installIcon';
import { dataUrlBlob, squarePng } from './squarePicture';

/** The side of the cover's square: the core keeps only this size (`COVER_SIDE`). */
export const COVER_SIDE = 96;

/**
 * The installation's picture as the lists show it, drawn as a `COVER_SIDE` square PNG in
 * base64: a pixel picture on its ground (without one, see-through: the game screen puts
 * its own tile under it), or its own picture or modpack icon. Null when the browser
 * cannot draw it.
 */
export async function drawCover(source: IconSource): Promise<string | null> {
  const look = lookOf(source);
  if (look.kind === 'image') {
    const blob =
      dataUrlBlob(look.src) ??
      (await fetch(look.src)
        .then((answer) => (answer.ok ? answer.blob() : null))
        .catch(() => null));
    return blob === null ? null : squarePng(blob, COVER_SIDE);
  }
  const art = artOf(look.key);
  const width = art.rows[0]?.length ?? 32;
  const canvas = document.createElement('canvas');
  canvas.width = COVER_SIDE;
  canvas.height = COVER_SIDE;
  const context = canvas.getContext('2d');
  if (context === null || width === 0) return null;
  if (look.ground !== null) {
    context.fillStyle = look.ground;
    context.fillRect(0, 0, COVER_SIDE, COVER_SIDE);
  }
  const cell = COVER_SIDE / width;
  for (const run of artRuns(art)) {
    context.fillStyle = run.fill;
    context.fillRect(run.x * cell, run.y * cell, run.w * cell, cell);
  }
  const url = canvas.toDataURL('image/png');
  const prefix = 'data:image/png;base64,';
  return url.startsWith(prefix) ? url.slice(prefix.length) : null;
}

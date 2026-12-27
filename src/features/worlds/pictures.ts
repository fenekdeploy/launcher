import type { WorldsMapOf } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

const PNG = /^data:image\/png;base64,[A-Za-z0-9+/]+={0,2}$/;

/** A picture from the core, only as the PNG data URL it makes and at most `max` long. */
export function pngDataUrl(value: unknown, max: number): string | null {
  return typeof value === 'string' && value.length <= max && PNG.test(value) ? value : null;
}

/** The longest map URL taken: a 256×256 map, written by the core, is far less. */
const MAX_MAP = 1_000_000;

/** Maps drawn while the launcher runs, by save; null for a save with too little to show. */
const drawn = new Map<string, string | null>();
const drawing = new Map<string, Promise<string | null>>();
/** One map is drawn at a time: each reads up to four region files. */
let queue: Promise<unknown> = Promise.resolve();

export function mapKey(of: WorldsMapOf): string {
  return of.kind === 'save' ? `save/${of.instanceId}/${of.save}` : `world/${of.world}`;
}

/** The map already drawn of a save, if any. */
export function drawnMap(of: WorldsMapOf): string | null | undefined {
  return drawn.get(mapKey(of));
}

/** The map of a save: drawn once, one save after another. A failure shows no map. */
export function drawMap(of: WorldsMapOf): Promise<string | null> {
  const key = mapKey(of);
  const known = drawn.get(key);
  if (known !== undefined) return Promise.resolve(known);
  const under = drawing.get(key);
  if (under !== undefined) return under;
  const next = queue
    .then(() => ipc.worldsMap(of))
    .then(
      (url) => pngDataUrl(url, MAX_MAP),
      () => null,
    )
    .then((url) => {
      drawn.set(key, url);
      drawing.delete(key);
      return url;
    });
  queue = next;
  drawing.set(key, next);
  return next;
}

/** Forgets one save's map, so it is drawn again: the world was played since. */
export function forgetMap(of: WorldsMapOf): void {
  const key = mapKey(of);
  if (!drawing.has(key)) drawn.delete(key);
}

/** Forgets the maps drawn, for tests. */
export function forgetMaps(): void {
  drawn.clear();
  drawing.clear();
  queue = Promise.resolve();
}

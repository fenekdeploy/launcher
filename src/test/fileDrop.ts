import { act } from '@testing-library/react';
import { emit } from '@tauri-apps/api/event';
import type { DroppedFile } from '../lib/contracts';
import type { Carried } from '../lib/fileDrop';

/** A file as the core hands it from a drop. */
export function dropped(name: string, text: string, more: Partial<DroppedFile> = {}): DroppedFile {
  const bytes = new TextEncoder().encode(text);
  return {
    name,
    size: bytes.length,
    data: btoa(String.fromCharCode(...bytes)),
    tail: false,
    ...more,
  };
}

/**
 * Drags something over `target` the way the core tells the page (where and how many,
 * no paths) and, unless `hold`, lets it go there. The test's mock answers what the
 * field then asks for, and must mock events.
 */
export async function dropOn(
  target: Element,
  carried: Carried = { items: 1, folders: 0, zips: 0 },
  { hold = false }: { hold?: boolean } = {},
): Promise<void> {
  // jsdom lays nothing out: the pointer is over the target.
  document.elementFromPoint = () => target;
  await act(async () => {
    await emit('file-drop', { phase: 'enter', x: 4, y: 4, ...carried });
    await emit('file-drop', { phase: 'over', x: 6, y: 6, items: 0, folders: 0, zips: 0 });
    if (!hold) await emit('file-drop', { phase: 'drop', x: 6, y: 6, ...carried });
  });
}

// Fields that take files or folders dropped on the window. The core keeps
// what was dropped; the page hears only where the pointer is and how many things it
// carries, and the field under it asks the core for them.
import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import type { DroppedFile, FileDropSignal } from './contracts';
import { onFileDrop } from './ipc';

/** What a drag carries, counted when it enters the window. */
export interface Carried {
  items: number;
  folders: number;
  zips: number;
}

function under(field: HTMLElement | null, signal: FileDropSignal): boolean {
  if (field === null || typeof document.elementFromPoint !== 'function') return false;
  const ratio = window.devicePixelRatio || 1;
  const found = document.elementFromPoint(signal.x / ratio, signal.y / ratio);
  return found !== null && field.contains(found);
}

/**
 * Makes `field` a place to drop on. `accepts` says whether it takes what is carried;
 * `onDrop` runs once when it is let go over the field. Returns what a drag the field
 * takes carries while it is over it, else null.
 */
export function useFileDrop(
  field: RefObject<HTMLElement | null>,
  options: {
    enabled: boolean;
    accepts?: (carried: Carried) => boolean;
    onDrop: (carried: Carried) => void;
  },
): Carried | null {
  const [over, setOver] = useState<Carried | null>(null);
  const latest = useRef(options);
  useLayoutEffect(() => {
    latest.current = options;
  });

  useEffect(() => {
    let carried: Carried = { items: 0, folders: 0, zips: 0 };
    const takes = (signal: FileDropSignal) => {
      const { enabled, accepts } = latest.current;
      return enabled && (accepts === undefined || accepts(carried)) && under(field.current, signal);
    };
    return onFileDrop((signal) => {
      switch (signal.phase) {
        case 'enter':
          carried = { items: signal.items, folders: signal.folders, zips: signal.zips };
          setOver(takes(signal) ? carried : null);
          break;
        case 'over':
          setOver(takes(signal) ? carried : null);
          break;
        case 'leave':
          setOver(null);
          break;
        case 'drop':
          carried = { items: signal.items, folders: signal.folders, zips: signal.zips };
          setOver(null);
          if (takes(signal)) latest.current.onDrop(carried);
          break;
      }
    });
  }, [field]);

  return options.enabled ? over : null;
}

const PICTURE_TYPES: Record<string, string> = {
  png: 'image/png',
  apng: 'image/apng',
  gif: 'image/gif',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  webp: 'image/webp',
  bmp: 'image/bmp',
};

/** A dropped file as a page File (its end only, when the core read the end); null
 * when the core did not read it because it is too large. The type comes from the
 * name: whoever takes it checks what it really is. */
export function fileOf(dropped: DroppedFile): File | null {
  if (dropped.data === null) return null;
  const binary = atob(dropped.data);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
  const extension = /\.([a-z0-9]+)$/i.exec(dropped.name)?.[1]?.toLowerCase() ?? '';
  return new File([bytes], dropped.name, { type: PICTURE_TYPES[extension] ?? '' });
}

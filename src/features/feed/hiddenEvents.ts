/**
 * Items the player hid from the feed's cards, by id: the nearest event's card, and our own
 * news. Kept in this computer's browser storage, at most 50 of each; a storage that
 * cannot be read or written keeps them for this run only.
 */
const MAX = 50;

/** A list of ids kept under `key`; only ids of `shape` are read or kept. */
export function idStore(key: string, shape: RegExp) {
  let memory: string[] | null = null;
  const read = (): string[] => {
    if (memory !== null) return memory;
    const kept: string[] = [];
    try {
      const raw: unknown = JSON.parse(localStorage.getItem(key) ?? '[]');
      if (Array.isArray(raw)) {
        for (const item of raw.slice(-MAX)) {
          if (typeof item === 'string' && shape.test(item) && !kept.includes(item)) kept.push(item);
        }
      }
    } catch {
      // Unreadable: none kept.
    }
    memory = kept;
    return kept;
  };
  return {
    has: (id: string): boolean => read().includes(id),
    add: (id: string) => {
      if (!shape.test(id)) return;
      memory = [...read().filter((item) => item !== id), id].slice(-MAX);
      try {
        localStorage.setItem(key, JSON.stringify(memory));
      } catch {
        // Kept for this run.
      }
    },
    /** For tests: none kept. */
    forget: () => {
      memory = null;
      try {
        localStorage.removeItem(key);
      } catch {
        // Nothing kept.
      }
    },
  };
}

/** An id as the feed's editorial writes them. The side panel still lists hidden events. */
const events = idStore('feed.hiddenEvents', /^[A-Za-z0-9._-]{1,64}$/);

export function isEventHidden(id: string): boolean {
  return events.has(id);
}

export function hideEvent(id: string) {
  events.add(id);
}

/** For tests: none hidden. */
export function forgetHiddenEvents() {
  events.forget();
}

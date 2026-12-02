/**
 * Bounded list of string ids kept in browser storage under one key; only ids matching
 * `shape` are read or saved. A storage that cannot be read or written keeps them for
 * this run only.
 */
export function idStore(key: string, shape: RegExp, max = 50) {
  let memory: string[] | null = null;
  const read = (): string[] => {
    if (memory !== null) return memory;
    const kept: string[] = [];
    try {
      const raw: unknown = JSON.parse(localStorage.getItem(key) ?? '[]');
      if (Array.isArray(raw)) {
        for (const item of raw.slice(-max)) {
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
      memory = [...read().filter((item) => item !== id), id].slice(-max);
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

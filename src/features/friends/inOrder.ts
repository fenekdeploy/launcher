/** Keeps answers that overtake one another from putting back what is already old. */
export interface InOrder {
  /** Asks again when a change went on meanwhile, since the answer may be from before it;
   * null when a later question is already answered. */
  read: <T>(ask: () => Promise<T>) => Promise<T | null>;
  change: <T>(act: () => Promise<T>) => Promise<T>;
}

export function inOrder(): InOrder {
  let changes = 0;
  let asked = 0;
  let answered = 0;
  return {
    read: async (ask) => {
      const turn = ++asked;
      for (;;) {
        const before = changes;
        const got = await ask();
        if (turn < answered) return null;
        if (before !== changes) continue;
        answered = turn;
        return got;
      }
    },
    change: async (act) => {
      changes += 1;
      try {
        return await act();
      } finally {
        changes += 1;
      }
    },
  };
}

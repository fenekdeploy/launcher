import type { ConsoleEntry } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

/** Lines the core keeps, and the most one read answers. */
export const KEEP = 10_000;
export const CORE_PAGE = 2_000;

/** Every line the core keeps now, for a copy or for the lines of one step. */
export async function allLines(): Promise<ConsoleEntry[]> {
  const lines: ConsoleEntry[] = [];
  let after = 0;
  // The game may print faster than this reads: it ends with what the core keeps.
  for (let pages = 0; pages * CORE_PAGE < KEEP; pages += 1) {
    const page = await ipc.readConsole(after);
    lines.push(...page.entries);
    after = page.lastSeq;
    if (page.entries.length < CORE_PAGE) break;
  }
  return lines;
}

import type { Stopped } from '../../lib/contracts';
import { isolate, strings } from '../../lib/strings';

const t = strings.crash.guard;

/** A row's words: how many of what, and where the first was. */
export function stoppedText(item: Stopped): { what: string; where: string } {
  const what = t[item.kind]({ count: item.count, id: isolate(item.id) });
  // The numbers as one run left to right, as the crash's own position.
  const position = isolate([item.x, item.y, item.z].map(String).join(', '));
  const where =
    item.dimension === undefined
      ? position
      : t.place({ dimension: isolate(item.dimension), position });
  return { what, where };
}

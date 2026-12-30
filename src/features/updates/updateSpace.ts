// An update of the launcher that waits for free space: how it says so, and the
// "Not enough space" window for it.
import type { UpdateSpace } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { strings } from '../../lib/strings';
import { openSpace } from '../space/spaceStore';

const t = strings.updates.space;

/** What the update needs and what is free. */
export function spaceNumbers({ need, free }: UpdateSpace): string {
  return t.barSub({ need: formatBytes(need), free: formatBytes(free) });
}

/** The same with its reason, where no title says it. */
export function spaceText(space: UpdateSpace): string {
  return `${t.barTitle}. ${spaceNumbers(space)}`;
}

export function openUpdateSpace(space: UpdateSpace) {
  openSpace({ need: space.need, free: space.free, instanceId: null, name: null, update: space });
}

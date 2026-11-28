import type { InstanceSummary } from '../../lib/contracts';
import { compareVersions } from '../instances/instanceOrder';

/** Minecraft 26.2 or later, its snapshots included: the game's friends list is there. */
export function hasGameFriends(versionId: string): boolean {
  const match = /^(\d+)\.(\d+)(?:[.-]|$)/.exec(versionId);
  if (match === null) return false;
  const major = Number(match[1]);
  const minor = Number(match[2]);
  return major > 26 || (major === 26 && minor >= 2);
}

/** The newest installation with the game's friends list, if any. */
export function newestWithGameFriends(instances: InstanceSummary[]): InstanceSummary | undefined {
  return instances
    .filter((i) => hasGameFriends(i.versionId))
    .sort((a, b) => compareVersions(a.versionId, b.versionId, (x, y) => x.localeCompare(y)))[0];
}

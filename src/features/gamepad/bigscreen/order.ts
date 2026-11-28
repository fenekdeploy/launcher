import type { InstanceSummary } from '../../../lib/contracts';

/** Played last first, then made last first. */
export function bigScreenOrder(instances: readonly InstanceSummary[]): InstanceSummary[] {
  const time = (at: string | null) => (at === null ? 0 : Date.parse(at) || 0);
  return [...instances].sort(
    (a, b) => time(b.lastPlayedAt) - time(a.lastPlayedAt) || time(b.createdAt) - time(a.createdAt),
  );
}

import type { TrafficUsage } from './contracts';

/** Everything the launcher downloaded in a month, from all sources. */
export function trafficTotal(usage: TrafficUsage): number {
  return usage.game + usage.java + usage.loaders + usage.mods + usage.metadata;
}

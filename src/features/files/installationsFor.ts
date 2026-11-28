import type { InstanceSummary, OpenedView } from '../../lib/contracts';

/** The installations a mod of `loader` fits come first: Quilt takes Fabric's mods. */
export function installationsFor(
  instances: readonly InstanceSummary[],
  loader: OpenedView['loader'],
): InstanceSummary[] {
  const fits = (instance: InstanceSummary) => {
    const kind = instance.loader?.kind ?? null;
    if (loader === null || kind === null) return false;
    if (loader === 'fabric') return kind === 'fabric' || kind === 'quilt';
    return kind === loader;
  };
  return [...instances].sort((a, b) => Number(fits(b)) - Number(fits(a)));
}

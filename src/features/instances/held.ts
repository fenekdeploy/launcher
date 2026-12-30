import type { AppSnapshot } from '../../lib/contracts';

/**
 * Whether work on an installation's files has to wait now: its own game or other work of
 * it runs, or work of no installation, such as moving the launcher's data. Another
 * installation's game or download does not hold it (the core's `hold_instance`).
 */
export function isHeld(
  instanceId: string,
  { activeOperation, instances }: Pick<AppSnapshot, 'activeOperation' | 'instances'>,
): boolean {
  if (activeOperation !== null && activeOperation.instanceId === null) return true;
  return (
    activeOperation?.instanceId === instanceId ||
    instances.some((i) => i.id === instanceId && i.busy)
  );
}

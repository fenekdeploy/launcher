import type { AppSnapshot, OperationProgress, OperationResult } from '../../lib/contracts';

/** The game of a room's installation on its way: installing now, or waiting its turn. */
export type RoomInstall = 'queued' | { progress: OperationProgress | null };

/** What the room's installation does now, from the launcher's own downloads. */
export function roomInstall(snapshot: AppSnapshot, room: string): RoomInstall | null {
  const ids = snapshot.instances.filter((i) => i.worldRoom === room).map((i) => i.id);
  const active = snapshot.activeOperation;
  if (active !== null && active.instanceId !== null && ids.includes(active.instanceId)) {
    const progress = snapshot.operationProgress;
    return { progress: progress?.operationId === active.operationId ? progress : null };
  }
  return snapshot.queue.some((q) => ids.includes(q.instanceId)) ? 'queued' : null;
}

/** How the room's installation failed to install last, unless it was cancelled. */
export function roomFailure(snapshot: AppSnapshot, room: string): OperationResult | null {
  const ids = snapshot.instances.filter((i) => i.worldRoom === room).map((i) => i.id);
  const last = snapshot.recentOperations.find(
    (r) => r.instanceId !== null && ids.includes(r.instanceId),
  );
  return last?.outcome === 'failed' && last.error !== null ? last : null;
}

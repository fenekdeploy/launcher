import { useEffect, useRef, useState } from 'react';
import type { AppSnapshot } from '../lib/contracts';

/**
 * Compatibility mode: when the game found no OpenGL it can run on, the core has
 * already turned the mode on, and when Direct3D 12 (or Zink) did not open the game, moved
 * the installation to LLVMpipe; it marks the crash `fix.compatRetry`; the game then starts again by itself, once for that run, so a
 * player with an old card sees the game rather than an error. The same for a phone's
 * game on Vulkan that crashed or stayed black (`graphicsRetry`): the core has
 * kept OpenGL for that driver. And a Mac's game on LWJGL 2 that crashed in macOS's window
 * code before its window opened (`windowRetry`), a fault that comes and goes. Only a run that ended
 * while this window was open: a crash kept from an earlier start never starts a game.
 */
export function useCompatRetry(
  snapshot: AppSnapshot | null,
  play: (instanceId: string) => void,
): void {
  const [opened] = useState(() => Date.now());
  const retried = useRef(new Set<string>());
  const playRef = useRef(play);
  useEffect(() => {
    playRef.current = play;
  });
  const last = snapshot?.lastRun ?? null;
  const idle = snapshot !== null && snapshot.currentRun === null;
  const runId =
    last !== null &&
    idle &&
    last.kind === 'game' &&
    last.probe === undefined &&
    (last.diagnosis?.fix?.compatRetry === true ||
      last.graphicsRetry === true ||
      last.windowRetry === true) &&
    last.endedAt !== null &&
    Date.parse(last.endedAt) >= opened
      ? last.runId
      : null;
  const instanceId = last?.instanceId ?? null;
  useEffect(() => {
    if (runId === null || instanceId === null || retried.current.has(runId)) return;
    retried.current.add(runId);
    playRef.current(instanceId);
  }, [runId, instanceId]);
}

import { StateDot } from '../../components/StateDot';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import type { roomOpen } from './useWorlds';

const t = strings.worlds;

/**
 * Whether a room is open, as a dot and words without a pill: "Open ·
 * 2 of 8" on a computer, "2 of 8" on a phone, whose dot already says it is open.
 * `openWords` replaces the open words where they are said otherwise (a friend's own
 * game, open while they play).
 */
export function RoomState({
  now,
  max,
  openWords,
}: {
  now: ReturnType<typeof roomOpen>;
  max: number;
  openWords?: string | undefined;
}) {
  if (now.open) {
    const label =
      openWords ??
      (onPhone()
        ? t.playingCount({ online: now.online, max })
        : t.openCount({ online: now.online, max }));
    return <StateDot tone="success" label={label} />;
  }
  if (now.restarting) return <StateDot tone="warning" label={t.restartingNow} />;
  return <StateDot tone="neutral" label={now.sleeping ? t.sleepingNow : t.closedNow} />;
}

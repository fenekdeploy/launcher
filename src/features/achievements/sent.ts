// Achievements newer than this launcher: the signed book brings their words in
// the launcher's language and their drawings. Learned with each check and each opening
// of the screen; the launcher's own catalog words and drawings win where it has them.
import type { AchievementSent } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

export interface Sent {
  name: string;
  how: string;
  /** `data:` URLs of its drawings. */
  picture: string | null;
  moving: string | null;
}

let known: ReadonlyMap<string, Sent> = new Map();

/** What the book brought for `id`, if anything. */
export function sentOf(id: string): Sent | undefined {
  return known.get(id);
}

/** Takes what a check or the screen brought, with the drawings of the ids `skip` does
 * not already draw. A drawing that does not come stays unknown (the emote shows). */
export async function learnSent(
  sent: Record<string, AchievementSent> | undefined,
  skip: (id: string) => boolean,
): Promise<void> {
  const next = new Map<string, Sent>();
  await Promise.all(
    Object.entries(sent ?? {}).map(async ([id, s]) => {
      const before = known.get(id);
      const draw = async (has: boolean, moving: boolean, had: string | null | undefined) => {
        if (!has || skip(id)) return null;
        if (had) return had;
        return ipc.achievementsPicture(id, moving).catch(() => null);
      };
      const [picture, moving] = await Promise.all([
        draw(s.picture, false, before?.picture),
        draw(s.moving, true, before?.moving),
      ]);
      next.set(id, { name: s.name, how: s.how, picture, moving });
    }),
  );
  known = next;
}

/** For tests: forgets everything. */
export function resetSent(): void {
  known = new Map();
}

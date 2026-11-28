import type { CrashDiagnosis } from '../../lib/contracts';
import { isolate, strings } from '../../lib/strings';

const t = strings.crash.changes;

/**
 * What the crash hit and where, for «Details»: a block or a creature, and the
 * world with its coordinates.
 */
export function crashPlace(diagnosis: CrashDiagnosis): {
  what: string | null;
  where: string | null;
} {
  const details = diagnosis.details;
  const what =
    details.entity === 'minecraft:player'
      ? t.player
      : details.entity !== undefined
        ? t.entity({ id: isolate(details.entity) })
        : details.block !== undefined
          ? t.block({ id: isolate(details.block) })
          : null;
  const world = diagnosis.inWorld?.world;
  const place = world !== undefined ? t.world({ world: isolate(world) }) : null;
  const thing = details.entity ?? details.block;
  const where =
    place === null
      ? null
      : details.position !== undefined && thing !== undefined
        ? t.position({ place, position: isolate(details.position) })
        : place;
  return { what, where };
}

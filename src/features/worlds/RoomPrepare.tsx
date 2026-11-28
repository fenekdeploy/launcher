import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Panel } from '../../components/Panel';
import type { WorldsRoom } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { RoomMessages } from './RoomActions';
import type { RoomActionsApi } from './useRoomActions';
import styles from './RoomWaiting.module.css';
import { gameVersionName } from '../../lib/format';

const t = strings.worlds.waiting;

/**
 * Download ahead, while the world is closed: the room's installation with Minecraft,
 * Java and the mods of its last session, so coming in takes seconds once it opens.
 * The mods are asked about first, as before Play.
 */
export function RoomPrepare({ room, actions }: { room: WorldsRoom; actions: RoomActionsApi }) {
  const mods = room.lastPack?.mods ?? room.mods;
  const what =
    room.lastPack == null
      ? t.prepGame({ version: gameVersionName(room.minecraft) })
      : mods === null
        ? t.prepWithSomeMods({ version: gameVersionName(room.minecraft) })
        : t.prepWithMods({ version: gameVersionName(room.minecraft), count: mods });
  return (
    <Panel title={t.prepTitle} level={3}>
      <div className={styles.when}>
        <p className={styles.muted}>{t.prepText}</p>
        <div className={styles.prepRow}>
          <span className={styles.prepIcon} data-done={actions.prepared ? 'true' : undefined}>
            <Icon name={actions.prepared ? 'check' : 'downloads'} size={18} />
          </span>
          <span className={styles.prepText}>
            <span className={styles.prepWhat}>{what}</span>
            <span className={styles.muted}>
              {actions.prepared
                ? t.prepDone
                : room.lastPack == null
                  ? t.prepNoteGame
                  : t.prepNoteMods}
            </span>
          </span>
          {!actions.prepared && (
            <Button
              size="small"
              aria-disabled={actions.busy || undefined}
              onClick={actions.prepare}
            >
              {t.prepButton}
            </Button>
          )}
        </div>
        <RoomMessages actions={actions} />
      </div>
    </Panel>
  );
}

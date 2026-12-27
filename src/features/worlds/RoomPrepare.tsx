import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Panel } from '../../components/Panel';
import { ProgressBar } from '../../components/ProgressBar';
import type { WorldsRoom } from '../../lib/contracts';
import { progressPercent } from '../../lib/format';
import { strings } from '../../lib/strings';
import { percentTail, stateLine } from '../downloads/operationText';
import { RoomMessages } from './RoomActions';
import type { RoomInstall } from './roomInstall';
import type { RoomActionsApi } from './useRoomActions';
import styles from './RoomWaiting.module.css';
import { gameVersionName } from '../../lib/format';

const t = strings.worlds.waiting;

/**
 * Download ahead, while the world is closed: the room's installation with Minecraft,
 * Java and the mods of its last session, so coming in takes seconds once it opens.
 * The mods are asked about first, as before Play.
 */
export function RoomPrepare({
  room,
  actions,
  install,
}: {
  room: WorldsRoom;
  actions: RoomActionsApi;
  install: RoomInstall | null;
}) {
  const mods = room.lastPack?.mods ?? room.mods;
  const what =
    room.lastPack == null
      ? t.prepGame({ version: gameVersionName(room.minecraft) })
      : mods === null
        ? t.prepWithSomeMods({ version: gameVersionName(room.minecraft) })
        : t.prepWithMods({ version: gameVersionName(room.minecraft), count: mods });
  const progress = install === null || install === 'queued' ? null : install.progress;
  const note = actions.prepared
    ? t.prepDone
    : install === 'queued'
      ? strings.downloads.queued
      : install !== null
        ? `${stateLine('install', progress)}${percentTail(progress)}`
        : room.lastPack == null
          ? t.prepNoteGame
          : t.prepNoteMods;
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
            <span className={styles.muted}>{note}</span>
            {!actions.prepared && install !== null && install !== 'queued' && (
              <ProgressBar
                className={styles.prepBar}
                value={progressPercent(progress)}
                label={strings.downloads.progress}
              />
            )}
          </span>
          {!actions.prepared && install === null && (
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

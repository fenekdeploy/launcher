import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import type { InstanceSummary, WorldsWaiting } from '../../lib/contracts';
import { gameVersionName } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { isolate } from '../mods/helpers';
import { ModNames } from './MissingMods';
import { modOfJar } from './modOfJar';
import { RoomTile } from './RoomIcon';
import { worldsErrorText } from './useWorlds';
import styles from './Worlds.module.css';

/**
 * A new world in the list of rooms that waits for its mods: what it waits for,
 * and Cancel; or why it was not made, with the way to play together all the same.
 */
export function WaitingWorld({
  world,
  instance,
  running,
  onDrop,
}: {
  world: WorldsWaiting;
  /** The installation whose mods it takes. */
  instance: InstanceSummary | null;
  /** A game runs now. */
  running: boolean;
  onDrop: () => void;
}) {
  const t = strings.worlds.waiting;
  const play = useCommand((requestId: string, id: string) => ipc.launchGame(id, requestId));
  const { mods, failed } = world;
  const lost = mods.filter((m) => m.state === 'not_found');
  const still = mods.some((m) => m.state === 'searching' || m.state === 'checking');
  // One that is nowhere ends the wait at once: the world cannot be made without it.
  const missing = lost.length > 0;
  const stopped = missing || failed !== null;
  const only = mods.length === 1 ? mods[0] : undefined;
  const lostOne = lost.length === 1 ? lost[0] : undefined;
  const slow = world.slow && !stopped && still;
  // Playing together without the world is offered only where no reason forbids those mods.
  const canOpen = failed === null && (missing || slow) && instance?.health === 'ready';
  return (
    <li className={styles.roomRow}>
      <RoomTile
        room={{ id: world.id, minecraft: instance?.versionId ?? '', icon: null }}
        className={styles.roomTile}
      />
      <div className={styles.rowLine}>
        <span className={styles.rowName} dir="auto">
          {world.name}
        </span>
      </div>
      <span className={styles.rowMeta}>
        {[
          instance === null ? null : `Minecraft ${gameVersionName(instance.versionId)}`,
          stopped
            ? t.notMade
            : only !== undefined && still
              ? t.metaOne({ mod: isolate(modOfJar(only.name)) })
              : t.metaMany({
                  ready: mods.filter((m) => m.state === 'ready').length,
                  total: mods.length,
                }),
        ]
          .filter((fact) => fact !== null)
          .join(' · ')}
      </span>
      <p className={styles.rowNote} role="status">
        {failed !== null ? (
          worldsErrorText(failed)
        ) : missing ? (
          lostOne !== undefined ? (
            t.missingOne({ mod: isolate(modOfJar(lostOne.name)) })
          ) : (
            <>
              <ModNames mods={lost} instanceId={world.instanceId} />
              <br />
              {t.missingMany}
            </>
          )
        ) : world.blocked ? (
          t.busy
        ) : (
          <>
            {only === undefined && still && (
              <>
                <ModNames mods={mods} instanceId={world.instanceId} />
                <br />
              </>
            )}
            {slow ? t.slow({ count: mods.length }) : t.note({ count: mods.length })}
          </>
        )}
      </p>
      <div className={styles.rowActions}>
        {canOpen && (
          <Button
            size="small"
            aria-disabled={running || play.pending || undefined}
            onClick={() => {
              if (!running && !play.pending) void play.run(instance.id);
            }}
          >
            {t.play}
          </Button>
        )}
        <Button size="small" variant={stopped && canOpen ? 'ghost' : 'secondary'} onClick={onDrop}>
          {stopped ? t.remove : t.stop}
        </Button>
      </div>
      {play.error !== null && (
        <div className={styles.rowWide}>
          <Notice tone="danger">{play.error}</Notice>
        </div>
      )}
    </li>
  );
}
